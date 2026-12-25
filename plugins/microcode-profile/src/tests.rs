use std::collections::BTreeSet;
use std::path::Path;

use hiewbie_strict_json::{self as json, Value};

use crate::listing::{PAGE, Source, Stream, page, refusal};
use crate::{Operand, Padding, Profile, Record, Role, Status, Symbol, TargetKind};

const DEMO: &str = include_str!("../../microcode/profiles/demo-transfer.ucode.json");
const DEMO_VECTORS: &str = include_str!("../../microcode/vectors/demo-transfer.tsv");
const INTEL: &str = include_str!("../../microcode/profiles/intel-8086.ucode.json");
const INTEL_VECTORS: &str = include_str!("../../microcode/vectors/intel-8086.tsv");
const SCHEMA: &str = include_str!("../../microcode/ucode.schema.json");

fn profile(text: &str) -> Profile {
    Profile::parse(text.as_bytes()).unwrap()
}

/// The records of a vector file: bytes and text.
fn vectors(text: &str) -> Vec<(Vec<u8>, String)> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (bytes, text) = line.split_once('\t').unwrap();
            let bytes = bytes
                .split(' ')
                .map(|byte| u8::from_str_radix(byte, 16).unwrap())
                .collect();
            (bytes, text.to_owned())
        })
        .collect()
}

struct Bytes(Vec<u8>);

impl Source for Bytes {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).unwrap();
        to.copy_from_slice(&self.0[start..start + to.len()]);
        Ok(())
    }
}

#[test]
fn the_shipped_profiles_decode_their_vectors() {
    for (text, expected, sample) in [
        (DEMO, DEMO_VECTORS, "demo-transfer.bin"),
        (INTEL, INTEL_VECTORS, "intel-8086.bin"),
    ] {
        let profile = profile(text);
        let expected = vectors(expected);
        for (bytes, text) in &expected {
            let record = profile.decode(0, bytes).unwrap();
            assert_eq!(record.length, bytes.len());
            assert_eq!(record.text().0, *text, "{bytes:02X?}");
        }
        let all: Vec<_> = expected
            .iter()
            .flat_map(|(bytes, _)| bytes.clone())
            .collect();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../microcode/profiles")
            .join(sample);
        assert_eq!(std::fs::read(path).unwrap(), all, "{sample}");
    }
}

#[test]
fn a_record_has_typed_operations() {
    let record = profile(INTEL).decode(0, &[0x78, 0x90, 0x16]).unwrap();
    assert_eq!(record.word, Some(0x16_9078));
    assert_eq!(record.status, Status::Decoded);
    let known = |text: &str| Symbol::Known(text.into());
    let [transfer, branch] = &record.operations[..] else {
        panic!("{record:?}");
    };
    assert_eq!(transfer.name, known("->"));
    assert!(transfer.infix);
    assert_eq!(
        transfer.operands,
        [
            Operand::Symbol(known("SIGMA")),
            Operand::Symbol(known("tmpB"))
        ]
    );
    assert_eq!(branch.name, known("CY"));
    assert_eq!(
        branch.operands,
        [Operand::Number {
            value: 8,
            decimal: true
        }]
    );
    // Without a map of addresses the 8 is a selector and leads nowhere.
    assert_eq!(branch.target, None);
    assert!(record.flags.is_empty());
    let (text, parts) = record.text();
    let parts: Vec<_> = parts
        .iter()
        .map(|part| (&text[part.range.clone()], part.role))
        .collect();
    assert_eq!(
        parts,
        [
            ("SIGMA", Role::Symbol),
            ("->", Role::Name),
            ("tmpB", Role::Symbol),
            ("CY", Role::Name),
            ("8", Role::Number),
        ]
    );
}

/// A machine with two-byte words: a name, a branch inside a block of four and
/// a jump and a call through tables.
fn mapped(extra: &str) -> String {
    format!(
        r#"{{"schema":1,"id":"mapped","revision":"2",
        "record":{{"bytes":2,"endian":"big","bits":12}},
        "fields":{{"op":[11,10],"to":[1,0],"low":[3,2,1,0]}},
        "rules":[
          {{"mask":"0xC00","value":"0x000","ops":[{{"name":"BR","args":[{{"field":"to"}}],"target":{{"kind":"branch","low":"to"}}}}]}},
          {{"mask":"0xC00","value":"0x400","ops":[{{"name":"JP","args":[{{"field":"low"}}],"target":{{"kind":"jump","field":"low","table":"jumps"}}}}]}},
          {{"mask":"0xC00","value":"0x800","ops":[{{"name":"CALL","target":{{"kind":"call","field":"low","table":"calls"}}}}]}}
        ],
        "addresses":{{"bits":8,"map":[{extra}],
          "tables":{{"jumps":{{"0":"0x40","1":"0x13","2":"0x99"}},"calls":{{"0":"0x10"}}}}}}}}"#
    )
}

#[test]
fn targets_need_exactly_one_known_record() {
    let map = r#"{"record":0,"count":4,"address":"0x10"},{"record":4,"count":4,"address":"0x40"}"#;
    let known = profile(&mapped(map));
    let target = |profile: &Profile, number: u64, bytes: [u8; 2]| {
        let record = profile.decode(number, &bytes).unwrap();
        record.operations[0]
            .target
            .map(|target| (target.kind, target.record, target.address))
    };
    // The low two bits of the address of record 5 change from 41h to 43h.
    assert_eq!(
        target(&known, 5, [0, 3]),
        Some((TargetKind::Branch, 7, 0x43))
    );
    assert_eq!(target(&known, 0, [4, 0]), Some((TargetKind::Jump, 4, 0x40)));
    assert_eq!(target(&known, 0, [4, 1]), Some((TargetKind::Jump, 3, 0x13)));
    assert_eq!(target(&known, 0, [8, 0]), Some((TargetKind::Call, 0, 0x10)));
    // The same selector without a table entry, an address without a record and
    // a record without an address.
    assert_eq!(target(&known, 0, [8, 1]), None);
    assert_eq!(target(&known, 0, [4, 2]), None);
    assert_eq!(target(&known, 8, [0, 3]), None);
    // Two addresses for a record, and two records for an address.
    let aliased = profile(&mapped(&format!(
        r#"{map},{{"record":0,"count":4,"address":"0x80"}}"#
    )));
    assert_eq!(target(&aliased, 0, [0, 3]), None);
    assert_eq!(aliased.decode(0, &[0, 3]).unwrap().address, None);
    let shared = profile(&mapped(&format!(
        r#"{map},{{"record":9,"count":1,"address":"0x40"}}"#
    )));
    assert_eq!(target(&shared, 0, [4, 0]), None);
    assert_eq!(
        target(&shared, 0, [4, 1]),
        Some((TargetKind::Jump, 3, 0x13))
    );
}

#[test]
fn the_state_gives_back_the_profile() {
    let map = r#"{"record":0,"count":4,"address":"0x10"}"#;
    for text in [DEMO, INTEL, &mapped(map)] {
        let profile = profile(text);
        let state = profile.state();
        assert!(state.len() < text.len() / 2, "{} bytes", state.len());
        assert_eq!(Profile::from_state(&state), Some(profile));
        // Bytes that end too early, or do not end, are not a profile.
        for end in 0..state.len() {
            assert_eq!(Profile::from_state(&state[..end]), None);
        }
        assert_eq!(Profile::from_state(&[&state[..], &[0]].concat()), None);
    }
}

#[test]
fn a_wrong_record_takes_one_stride_and_a_short_one_the_rest() {
    let intel = profile(INTEL);
    let status = |bytes: &[u8]| {
        let Record { length, status, .. } = intel.decode(0, bytes).unwrap();
        (length, status)
    };
    assert_eq!(status(&[0x78, 0x90, 0x16, 0xff]), (3, Status::Decoded));
    assert_eq!(status(&[0x78, 0x90, 0x36, 0xff]), (3, Status::Padding));
    assert_eq!(status(&[0x78, 0x90]), (2, Status::Truncated));
    assert_eq!(status(&[0x78]), (1, Status::Truncated));
    assert_eq!(intel.decode(0, &[]), None);
    assert_eq!(
        profile(DEMO).decode(0, &[0, 0xa6]).unwrap().status,
        Status::Unknown
    );
}

/// A profile with one rule for every word.
fn words(record: &str, fields: &str) -> String {
    format!(
        r#"{{"schema":1,"id":"w","revision":"1","record":{record},"fields":{fields},
        "rules":[{{"mask":"0x0","value":"0x0","ops":[{{"name":"W","args":[{{"field":"f"}}]}}]}}]}}"#
    )
}

#[test]
fn byte_order_width_and_padding_follow_the_record() {
    let bytes = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0];
    let all = format!(
        "[{}]",
        (0..64)
            .rev()
            .map(|bit| bit.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    let text = |record: &str, fields: &str| {
        let profile = profile(&words(record, &format!(r#"{{"f":{fields}}}"#)));
        profile.decode(0, &bytes).unwrap().text().0
    };
    assert_eq!(
        text(r#"{"bytes":8,"bits":64,"endian":"big"}"#, &all),
        "W 0x123456789ABCDEF0"
    );
    assert_eq!(
        text(r#"{"bytes":8,"bits":64,"endian":"little"}"#, &all),
        "W 0xF0DEBC9A78563412"
    );
    // A permutation: the lowest bit of the word is the highest of the field.
    assert_eq!(
        text(r#"{"bytes":1,"bits":8}"#, "[0,1,2,3,4,5,6,7]"),
        "W 0x48"
    );
    // 3412h has more than 13 bits.
    let narrow = r#"{"bytes":2,"bits":13,"endian":"little","padding":"#;
    assert_eq!(
        text(&format!("{narrow}\"zero\"}}"), "[12]"),
        "#UNK ; padding is not zero, word 0x3412"
    );
    assert_eq!(text(&format!("{narrow}\"ignore\"}}"), "[12,4]"), "W 0x3");
    assert_eq!(profile(INTEL).layout.padding, Padding::Zero);
}

#[test]
fn a_mistake_is_named_with_its_place() {
    let demo = |from: &str, to: &str| {
        assert_eq!(DEMO.matches(from).count(), 1, "{from}");
        Profile::parse(DEMO.replace(from, to).as_bytes()).unwrap_err()
    };
    for (from, to, message) in [
        (
            "\"schema\": 1",
            "\"schema\": 2",
            "$.schema: only schema 1 is supported",
        ),
        ("\"schema\": 1,", "", "$: it has no field \"schema\""),
        (
            "\"schema\": 1,",
            "\"schema\": 1, \"schema\": 1,",
            "Invalid JSON: the field \"schema\" appears twice at line 3",
        ),
        (
            "\"revision\"",
            "\"version\"",
            "$: it has an unknown field \"version\"",
        ),
        (
            "demo.transfer",
            "demo transfer",
            "$.id: it needs 1 to 40 letters, digits, dots, hyphens or underscores",
        ),
        (
            "Demo transfer machine",
            "Demo\\u202e",
            "$.name: it needs 1 to 60 printable ASCII characters",
        ),
        (
            "\"bytes\": 1",
            "\"bytes\": 9",
            "$.record.bytes: it is not a whole number from 1 to 8",
        ),
        (
            "\"bits\": 8",
            "\"bits\": 9",
            "$.record.bits: it is not a whole number from 1 to 8",
        ),
        (
            "\"little\"",
            "\"middle\"",
            "$.record.endian: \"middle\" is not little or big",
        ),
        (
            "[3, 2]",
            "[3, 8]",
            "$.fields.src[1]: it is not a whole number from 0 to 7",
        ),
        ("[3, 2]", "[3, 3]", "$.fields.src[1]: bit 3 appears twice"),
        ("[3, 2]", "[]", "$.fields.src: the list is empty"),
        (
            "\"1\": \"R1\"",
            "\"0x0\": \"R1\"",
            "$.tables.reg.0x0: this number appears twice",
        ),
        (
            "\"1\": \"R1\"",
            "\"one\": \"R1\"",
            "$.tables.reg.one: its name is not a number",
        ),
        (
            "\"R1\"",
            "\"R1 \"",
            "$.tables.reg.1: it has a space at an end",
        ),
        (
            "\"0xf0\"",
            "\"0x1f0\"",
            "$.rules[0].mask: 0x1f0 has more than 8 bits",
        ),
        (
            "\"0xf0\"",
            "240",
            "$.rules[0].mask: it is a number, not text",
        ),
        (
            "\"0xf0\"",
            "\"f0\"",
            "$.rules[0].mask: it needs 0x and up to 16 hex digits",
        ),
        (
            "\"0xa0\"",
            "\"0xa1\"",
            "$.rules[0].value: it has bits outside the mask",
        ),
        (
            "\"name\": \"MOV\"",
            "\"name\": \"\"",
            "$.rules[0].ops[0].name: it needs 1 to 24 printable ASCII characters",
        ),
        (
            "{ \"field\": \"src\"",
            "{ \"field\": \"none\"",
            "$.rules[0].ops[0].args[0].field: there is no field none",
        ),
        (
            "\"dst\", \"table\": \"reg\"",
            "\"dst\", \"table\": \"r\"",
            "$.rules[0].ops[0].args[1].table: there is no table r",
        ),
        (
            "\"name\": \"MOV\",",
            "\"name\": \"MOV\", \"target\": {\"kind\": \"jump\", \"field\": \"src\", \"table\": \"t\"},",
            "$.rules[0].ops[0].target.table: addresses has no table t",
        ),
        (
            "\"name\": \"MOV\",",
            "\"name\": \"MOV\", \"target\": {\"kind\": \"jump\"},",
            "$.rules[0].ops[0].target: it needs \"low\", or \"field\" and \"table\"",
        ),
    ] {
        assert_eq!(demo(from, to), message);
    }
    let rules = |second: &str| {
        DEMO.replace(
            "\"rules\": [{",
            &format!("\"rules\": [{{{second}, \"ops\": [{{\"name\": \"X\"}}]}}, {{"),
        )
    };
    // A0h also matches, so the order of the rules would matter.
    assert_eq!(
        Profile::parse(rules("\"mask\": \"0x80\", \"value\": \"0x80\"").as_bytes()).unwrap_err(),
        "$.rules[1]: some words match it and also rules[0]"
    );
    let apart =
        Profile::parse(rules("\"mask\": \"0x80\", \"value\": \"0x00\"").as_bytes()).unwrap();
    assert_eq!(apart.decode(0, &[0x7f]).unwrap().text().0, "X");
    assert_eq!(apart.decode(0, &[0xa6]).unwrap().text().0, "MOV R1, R2");
}

#[test]
fn a_profile_has_limits() {
    let rules = |count: usize| {
        let rules: Vec<_> = (0..count)
            .map(|index| {
                format!(r#"{{"mask":"0xffff","value":"0x{index:x}","ops":[{{"name":"A"}}]}}"#)
            })
            .collect();
        format!(
            r#"{{"schema":1,"id":"m","revision":"1","record":{{"bytes":2,"bits":16,"endian":"big"}},"fields":{{}},"rules":[{}]}}"#,
            rules.join(",")
        )
    };
    let most = profile(&rules(1024));
    assert_eq!(most.decode(0, &[3, 0xff]).unwrap().text().0, "A");
    assert_eq!(most.decode(0, &[4, 0]).unwrap().status, Status::Unknown);
    assert_eq!(
        Profile::parse(rules(1025).as_bytes()).unwrap_err(),
        "$.rules: more than 1024 items"
    );
    let entries: Vec<_> = (0..4097)
        .map(|index| format!("\"{index}\":\"a\""))
        .collect();
    let tables = DEMO.replace(
        "\"tables\": {",
        &format!("\"tables\": {{\"big\":{{{}}},", entries.join(",")),
    );
    assert_eq!(
        Profile::parse(tables.as_bytes()).unwrap_err(),
        "$.tables.big: more than 4096 entries"
    );
}

#[test]
fn a_page_has_the_rows_of_its_records() {
    let demo = profile(DEMO);
    let mut source = Bytes(vec![0xff, 0xa6, 0, 0xa9]);
    assert_eq!(
        page(&demo, &mut source, 1, 0).unwrap(),
        "V Demo transfer machine (demo.transfer 1.0.0)\n\
         V Record 0 is at offset 1h, 1 byte each, 8 bits\n\
         G 1 1 0  A6  MOV R1, R2\n\
         G 2 1 1  00  #UNK ; word 0x0\n\
         S 7 15 dim\n\
         G 3 1 2  A9  MOV R2, R1\n\
         M 3 records\n\
         U F5 This is the last page\n\
         U F6 This is the first page\n"
    );
    // The cursor is at the end of the file.
    assert_eq!(
        page(&demo, &mut source, 4, 0).unwrap(),
        "V Demo transfer machine (demo.transfer 1.0.0)\n\
         V There are no bytes from the cursor on\n\
         M No records\n"
    );
    let mut source = Bytes(vec![0x78, 0x90, 0x16, 0x78, 0x90]);
    let intel = page(&profile(INTEL), &mut source, 0, 0).unwrap();
    assert!(
        intel.contains("\nG 0 3 0  78 90 16  SIGMA -> tmpB | CY 8\n"),
        "{intel}"
    );
    assert!(intel.contains("\nG 3 2 1  78 90     #TRUNC\n"), "{intel}");
}

#[test]
fn a_target_in_the_file_is_a_part_of_the_row() {
    let map = r#"{"record":0,"count":4,"address":"0x10"},{"record":4,"count":4,"address":"0x40"}"#;
    let profile = profile(&mapped(map));
    // BR 1, JP 1 to the record 3 that is not complete, CALL 0.
    let mut source = Bytes(vec![0xee, 0, 1, 4, 1, 8, 0, 0]);
    let rows = page(&profile, &mut source, 1, 0).unwrap();
    let rows: Vec<_> = rows.lines().skip(2).take(10).collect();
    assert_eq!(
        rows,
        [
            "G 1 2 0  10  00 01  BR 0x1",
            "L 0 17 1 2",
            "L 17 3 3 2",
            "G 3 2 1  11  04 01  JP 0x1",
            "G 5 2 2  12  08 00  CALL",
            "L 0 14 5 2",
            "L 14 4 1 2",
            "G 7 1 3  13  00     #TRUNC",
            "S 14 6 dim",
            "M 4 records",
        ]
    );
}

/// #1504: the text behind a target belongs to the word again.
#[test]
fn operations_behind_a_target_are_a_part_of_their_own() {
    let row = |last: &str| {
        let text = format!(
            r#"{{"schema":1,"id":"t","revision":"1","record":{{"bytes":1,"bits":8}},
            "fields":{{"to":[3,2,1,0]}},
            "rules":[{{"mask":"0x0","value":"0x0","ops":[
              {{"name":"GOTO","args":[{{"field":"to"}}],"target":{{"kind":"jump","low":"to"}}}}{last}]}}],
            "addresses":{{"bits":8,"map":[{{"record":0,"count":16,"address":"0x0"}}]}}}}"#
        );
        let report = page(&profile(&text), &mut Bytes(vec![5; 16]), 0, 0).unwrap();
        let rows: Vec<_> = report.lines().skip(2).map(str::to_owned).collect();
        rows.into_iter()
            .take_while(|row| !row.starts_with("G 1 "))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        row(""),
        [" 0  00  05  GOTO 0x5", "L 0 17 0 1", "L 17 3 5 1"].map(|row| {
            if row.starts_with('L') {
                row.to_owned()
            } else {
                format!("G 0 1 {row}")
            }
        })
    );
    assert_eq!(
        row(r#",{"name":"READ"},{"name":"ALU"}"#),
        [
            "G 0 1  0  00  05  GOTO 0x5 | READ | ALU",
            "L 0 17 0 1",
            "L 17 3 5 1",
            "L 20 13 0 1"
        ]
    );
    // The row is cut at 120 characters, and so is its last part.
    let long = format!(r#",{{"name":"{}"}}"#, "x".repeat(24)).repeat(5);
    let cut = row(&long);
    assert_eq!(cut[0].len(), "G 0 1 ".len() + 120);
    assert_eq!(cut[3], "L 20 100 0 1");
}

#[test]
fn words_that_differ_in_a_high_bit_have_their_own_rules() {
    let text = r#"{"schema":1,"id":"w","revision":"1",
        "record":{"bytes":8,"bits":64,"endian":"big"},"fields":{"top":[63,62]},
        "rules":[
          {"mask":"0xffffffffffffffff","value":"0x8000000000000001","ops":[{"name":"HIGH"}]},
          {"mask":"0xffffffffffffffff","value":"0x4000000000000001","ops":[{"name":"LOW"}]},
          {"mask":"0xc000000000000000","value":"0xc000000000000000",
           "ops":[{"name":"BOTH","args":[{"field":"top"}]}]}]}"#;
    let mut words = Vec::new();
    for top in [0x80, 0x40, 0xc0, 0] {
        words.extend([top, 0, 0, 0, 0, 0, 0, 1]);
    }
    let report = page(&profile(text), &mut Bytes(words), 0, 0).unwrap();
    let rows: Vec<_> = report
        .lines()
        .filter(|row| row.starts_with("G "))
        .map(|row| row.rsplit("01  ").next().unwrap())
        .collect();
    assert_eq!(rows, ["HIGH", "LOW", "BOTH 0x3", "#UNK ; word 0x1"]);
}

#[test]
fn a_long_stream_has_pages() {
    let demo = profile(DEMO);
    let mut source = Bytes(vec![0xa6; 600]);
    let count = |report: &str| report.lines().filter(|line| line.starts_with("G ")).count();
    let first = page(&demo, &mut source, 0, 0).unwrap();
    assert_eq!(count(&first) as u64, PAGE);
    assert!(
        first.contains("\nM Records 0 to 255 of 600, page 1 of 3\n"),
        "{first}"
    );
    assert!(first.contains("\nU F6 "), "{first}");
    assert!(!first.contains("\nU F5 "), "{first}");
    let last = page(&demo, &mut source, 0, 512).unwrap();
    assert_eq!(count(&last), 88);
    assert!(last.contains("\nG 512 1 512  A6  MOV R1, R2\n"), "{last}");
    assert!(
        last.contains("\nM Records 512 to 599 of 600, page 3 of 3\n"),
        "{last}"
    );
    let stream = Stream::new(&demo, &source, 0);
    assert_eq!(
        [0, 256, 512].map(|first| stream.next_page(first)),
        [256, 512, 512]
    );
    // A record behind the end belongs to the last page.
    assert_eq!(page(&demo, &mut source, 0, 9999).unwrap(), last);
}

#[test]
fn long_rows_and_reasons_are_cut() {
    let text = "x".repeat(24);
    let operand = format!(r#"{{"name":"{text}","args":["{text}","{text}","{text}","{text}"]}}"#);
    let operations = vec![operand; 8].join(",");
    let profile = profile(&format!(
        r#"{{"schema":1,"id":"long","revision":"1","record":{{"bytes":1,"bits":8}},"fields":{{}},
        "rules":[{{"mask":"0x0","value":"0x0","ops":[{operations}]}}]}}"#
    ));
    let report = page(&profile, &mut Bytes(vec![0]), 0, 0).unwrap();
    let row = report.lines().nth(2).unwrap();
    assert_eq!(row.len(), "G 0 1 ".len() + 120);
    assert!(row.ends_with("..."));
    assert_eq!(refusal("a\u{202e}\nb"), "X a??b\n");
    assert_eq!(refusal(&"y".repeat(200)).len(), 123);
}

/// A profile that uses every field of the format.
const COMPLETE: &str = r#"{
  "$schema": "ucode.schema.json", "schema": 1, "id": "all", "revision": "1", "name": "All",
  "provenance": ["a"], "evidence": ["b"], "limitations": ["c"],
  "record": { "bytes": 2, "bits": 12, "endian": "big", "padding": "ignore" },
  "fields": { "to": [3, 2, 1, 0] },
  "tables": { "names": { "0x0": "ZERO" } },
  "rules": [{
    "mask": "0x800", "value": "0x0",
    "flags": [{ "bit": 10, "name": "F" }],
    "ops": [
      { "name": { "field": "to", "table": "names" }, "form": "infix",
        "args": ["A", { "field": "to", "format": "decimal" }],
        "unless": { "mask": "0xf", "value": "0xf" },
        "target": { "kind": "branch", "low": "to" } },
      { "name": "CALL", "target": { "kind": "call", "field": "to", "table": "entries" } }
    ]
  }],
  "addresses": {
    "bits": 13,
    "map": [{ "record": 0, "count": 16, "address": "0x100" }],
    "tables": { "entries": { "0": "0x104" } }
  }
}"#;

/// The names of the fields that a schema lists, or that a profile has.
fn field_names(value: &Value, in_schema: bool, names: &mut BTreeSet<String>) {
    match value {
        Value::List(items) => {
            for item in items {
                field_names(item, in_schema, names);
            }
        }
        Value::Object(fields) => {
            for (name, value) in fields {
                match (&**name, value) {
                    ("properties", Value::Object(listed)) if in_schema => {
                        names.extend(listed.iter().map(|(name, _)| name.to_string()));
                    }
                    _ if !in_schema => _ = names.insert(name.to_string()),
                    _ => {}
                }
                field_names(value, in_schema, names);
            }
        }
        _ => {}
    }
}

#[test]
fn the_schema_lists_the_fields_that_the_plugin_reads() {
    let all = profile(COMPLETE);
    assert_eq!(
        all.decode(0, &[0xf4, 0]).unwrap().text().0,
        "A ZERO 0 | CALL [F]"
    );
    let names = |text: &str, in_schema| {
        let mut names = BTreeSet::new();
        field_names(
            &json::parse(text.as_bytes()).unwrap(),
            in_schema,
            &mut names,
        );
        names
    };
    let mut used = names(COMPLETE, false);
    // The profile chooses these names itself.
    for own in ["names", "0x0", "entries", "0", "to"] {
        assert!(used.remove(own), "{own}");
    }
    assert_eq!(names(SCHEMA, true), used);
}
