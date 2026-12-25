//! The packed microcode plugin gives the rows of its vectors, reads only the
//! page that it shows and refuses a wrong profile.

use hiewbie_core::extensions::Artifact;
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    ContributedInstruction, ContributedStatus, DecodeRequest, DecoderSetup,
    MAX_DECODER_CONFIG_BYTES, RecordWindow, TargetKind,
};

use super::*;

const PLUGIN: &[u8] = include_bytes!("../../../../plugins/microcode/microcode.hxe");
const DEMO: &str = include_str!("../../../../plugins/microcode/profiles/demo-transfer.ucode.json");
const DEMO_BYTES: &[u8] =
    include_bytes!("../../../../plugins/microcode/profiles/demo-transfer.bin");
const DEMO_VECTORS: &str = include_str!("../../../../plugins/microcode/vectors/demo-transfer.tsv");
const INTEL: &str = include_str!("../../../../plugins/microcode/profiles/intel-8086.ucode.json");
const INTEL_BYTES: &[u8] = include_bytes!("../../../../plugins/microcode/profiles/intel-8086.bin");
const INTEL_VECTORS: &str = include_str!("../../../../plugins/microcode/vectors/intel-8086.tsv");

/// One run of the command, with the keys that follow.
struct Listing {
    analysis: Analysis,
    bytes: Vec<u8>,
    /// Bytes that the module read since the last report.
    read: usize,
}

impl Listing {
    fn open(profile: &str, bytes: &[u8], cursor: u64) -> (Self, Report) {
        let mut listing = Self::start(profile, bytes, cursor);
        let report = listing.run().unwrap();
        (listing, report)
    }

    fn start(profile: &str, bytes: &[u8], cursor: u64) -> Self {
        let Descriptor::Analysis(manifest) = Artifact::parse(PLUGIN).unwrap().descriptor else {
            panic!("expected a plugin");
        };
        let plugin = Plugin::load(PLUGIN, &manifest).unwrap();
        let mut editor = editor(bytes.to_vec());
        editor
            .dispatch(Command::Goto(FileOffset::new(cursor)))
            .unwrap();
        let given = Given {
            arguments: vec![profile.as_bytes().to_vec()],
            ..Given::default()
        };
        let Started { analysis, .. } = start(&plugin, &manifest, &mut editor, given).unwrap();
        Self {
            analysis,
            bytes: bytes.to_vec(),
            read: 0,
        }
    }

    fn run(&mut self) -> Result<Report, Rejection> {
        let Self {
            analysis,
            bytes,
            read,
        } = self;
        *read = 0;
        analysis.run(&AtomicBool::new(false), &mut |offset, out: &mut [u8]| {
            *read += out.len();
            let at = offset as usize;
            out.copy_from_slice(&bytes[at..at + out.len()]);
            Ok(())
        })
    }

    fn key(&mut self, name: &str) -> Report {
        assert!(self.analysis.event(ViewEvent {
            row: 0,
            column: 0,
            key: ViewKey::Action(ActionKey::parse(name).unwrap()),
        }));
        self.run().unwrap()
    }
}

/// The rows of the records: their text and the bytes to which they lead.
fn records(report: &Report) -> Vec<(&str, (u64, u64))> {
    report
        .view
        .iter()
        .filter_map(|row| Some((row.text.as_str(), row.link?)))
        .collect()
}

#[test]
fn one_module_lists_the_vectors_of_every_profile() {
    for (profile, bytes, vectors) in [
        (DEMO, DEMO_BYTES, DEMO_VECTORS),
        (INTEL, INTEL_BYTES, INTEL_VECTORS),
    ] {
        // The stream starts behind a header of five bytes.
        let file = [&[0xee; 5], bytes].concat();
        let (_, report) = Listing::open(profile, &file, 5);
        let rows = records(&report);
        let expected: Vec<_> = vectors
            .lines()
            .filter(|row| !row.starts_with('#'))
            .collect();
        assert_eq!(rows.len(), expected.len());
        let mut offset = 5;
        for (number, ((row, link), expected)) in rows.iter().zip(expected).enumerate() {
            let (bytes, text) = expected.split_once('\t').unwrap();
            let length = bytes.split(' ').count() as u64;
            assert_eq!(*link, (offset, length), "{row}");
            let words = format!("{number}  {}  {text}", bytes.to_uppercase());
            assert_eq!(row.trim_start(), words);
            offset += length;
        }
        assert_eq!(offset, file.len() as u64);
    }
    // The same bytes with another profile give another listing.
    let (_, report) = Listing::open(DEMO, INTEL_BYTES, 0);
    assert_eq!(report.view[2].text, " 0  78  #UNK ; word 0x78");
    let renamed = DEMO.replace("\"R1\"", "\"ACC\"");
    let (_, report) = Listing::open(&renamed, DEMO_BYTES, 0);
    assert_eq!(report.view[2].text, "0  A6  MOV ACC, R2");
}

#[test]
fn a_page_reads_only_its_records() {
    // A full control store of the 8086 and two bytes.
    let store: Vec<u8> = INTEL_BYTES[..3]
        .iter()
        .copied()
        .cycle()
        .take(512 * 3 + 2)
        .collect();
    let (mut listing, first) = Listing::open(INTEL, &store, 0);
    assert_eq!(listing.read, 256 * 3);
    assert_eq!(
        first.message.as_deref(),
        Some("Records 0 to 255 of 513, page 1 of 3")
    );
    assert_eq!(records(&first).len(), 256);
    let second = listing.key("F5");
    assert_eq!(listing.read, 256 * 3);
    assert_eq!(
        records(&second)[0],
        ("256  78 90 16  SIGMA -> tmpB | CY 8", (768, 3))
    );
    let third = listing.key("F5");
    assert_eq!(listing.read, 2);
    assert_eq!(records(&third), [("512  78 90     #TRUNC", (1536, 2))]);
    // The last page and the first one stay.
    assert!(listing.key("F5") == third);
    assert!(listing.key("F6") == second);
    assert!(listing.key("F6") == first);
    assert!(listing.key("F6") == first);
}

#[test]
fn a_wrong_profile_reads_nothing() {
    let reason = |profile: &str| {
        let mut listing = Listing::start(profile, DEMO_BYTES, 0);
        let Err(Rejection::Refused(reason)) = listing.run() else {
            panic!("the profile was accepted");
        };
        assert_eq!(listing.read, 0);
        reason
    };
    assert_eq!(
        reason(&DEMO.replace("\"schema\": 1", "\"schema\": 2")),
        "$.schema: only schema 1 is supported"
    );
    assert_eq!(
        reason(&DEMO.replace("0xa0", "0xa1")),
        "$.rules[0].value: it has bits outside the mask"
    );
}

fn plugin() -> Plugin {
    let Descriptor::Analysis(manifest) = Artifact::parse(PLUGIN).unwrap().descriptor else {
        panic!("expected a plugin");
    };
    Plugin::load(PLUGIN, &manifest).unwrap()
}

pub(super) fn configure(plugin: &Plugin, profile: &str) -> Result<DecoderSetup, String> {
    let architecture = &plugin.architectures()[0];
    plugin
        .configure(architecture, profile.as_bytes(), crate::decoder::monotonic)
        .unwrap()
}

/// Decode `bytes` at address 1000h, where record `first` starts.
pub(super) fn decode(
    plugin: &Plugin,
    setup: &DecoderSetup,
    bytes: &[u8],
    first: u64,
) -> Vec<ContributedInstruction> {
    let mut architecture = plugin.architectures()[0].clone();
    architecture.longest = setup.record;
    let request = DecodeRequest {
        architecture: &architecture,
        profile: None,
        address: VirtualAddress::new(0x1000),
        before: &[],
        bytes,
        endian: Endian::Little,
        count: 64,
        records: Some(RecordWindow {
            state: &setup.state,
            first,
        }),
    };
    plugin.decode(&request, crate::decoder::monotonic).unwrap()
}

/// The text of a row as the listing has it: with the mark, and without the
/// logical address.
fn listed(row: &ContributedInstruction) -> String {
    match row.status {
        ContributedStatus::Unknown => format!("#UNK ; {}", row.text),
        ContributedStatus::Truncated => "#TRUNC".into(),
        _ => {
            let (text, _) = row.text.split_once(" ; ").unwrap_or((&row.text, ""));
            text.to_owned()
        }
    }
}

#[test]
fn decode_has_the_rows_of_the_listing() {
    let plugin = plugin();
    for (profile, name, bytes, vectors) in [
        (DEMO, "Demo transfer machine", DEMO_BYTES, DEMO_VECTORS),
        (INTEL, "Intel 8086", INTEL_BYTES, INTEL_VECTORS),
    ] {
        let setup = configure(&plugin, profile).unwrap();
        assert_eq!(setup.title, name);
        let record = usize::from(setup.record);
        let expected: Vec<_> = vectors
            .lines()
            .filter(|row| !row.starts_with('#'))
            .map(|row| row.split_once('\t').unwrap().1)
            .collect();
        let rows = decode(&plugin, &setup, bytes, 0);
        assert_eq!(rows.iter().map(listed).collect::<Vec<_>>(), expected);
        let lengths = rows.iter().map(|row| row.length).sum::<usize>();
        assert_eq!(lengths, bytes.len());
        // A later window gives the same rows.
        let later = decode(&plugin, &setup, &bytes[2 * record..], 2);
        assert_eq!(later[0].text, rows[2].text);
    }
}

#[test]
fn a_known_target_is_the_address_of_its_record() {
    // Jumps through a table of two addresses.
    let profile = r#"{"schema":1,"id":"jumps","revision":"1",
        "record":{"bytes":2,"endian":"big","bits":12},
        "fields":{"low":[3,2,1,0]},
        "rules":[{"mask":"0x000","value":"0x000","ops":[{"name":"JP","args":[{"field":"low"}],
          "target":{"kind":"call","field":"low","table":"jumps"}}]}],
        "addresses":{"bits":8,"map":[{"record":0,"count":8,"address":"0x40"}],
          "tables":{"jumps":{"0":"0x45","1":"0x40","2":"0x99"}}}}"#;
    let plugin = plugin();
    let setup = configure(&plugin, profile).unwrap();
    // The window starts at record 3, so record 5 is two records behind it and
    // record 0 three records in front of it.
    let rows = decode(&plugin, &setup, &[0, 0, 0, 1, 0, 2], 3);
    let targets: Vec<_> = rows
        .iter()
        .map(|row| {
            row.targets
                .iter()
                .map(|target| (target.kind, target.address.get()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        targets,
        [
            vec![(TargetKind::Call, 0x1004)],
            vec![(TargetKind::Call, 0xffa)],
            vec![],
        ]
    );
    assert_eq!(rows[0].text, "JP 0x0 ; 43");
}

#[test]
fn decode_refuses_a_wrong_profile_with_its_reason() {
    let plugin = plugin();
    let reason = configure(&plugin, "{}").unwrap_err();
    assert!(reason.starts_with("$: "), "{reason}");
    let reason = configure(&plugin, "").unwrap_err();
    assert!(!reason.is_empty());
}

/// Profiles of a megabyte at the limits of `PROFILES.md`, with the text that
/// they give for a word of zeros. The JSON has indentation where the size
/// allows it.
fn largest_profiles() -> Vec<(&'static str, String)> {
    let profile = |fields: &str, tables: &str, rules: &str, addresses: &str| {
        format!(
            r#"{{"schema":1,"id":"big","revision":"1",
            "record":{{"bytes":4,"bits":32,"endian":"little"}},
            "fields":{{{fields}}},"tables":{{{tables}}},"rules":[{rules}]{addresses}}}"#
        )
    };
    // 64 fields with names of 24 characters that differ at the end.
    let field = |index: usize| format!("field_{index:018}");
    let fields = |bits: usize| {
        let bits: Vec<_> = (0..bits).map(|bit| bit.to_string()).collect();
        let fields: Vec<_> = (0..64)
            .map(|index| format!(r#""{}":[{}]"#, field(index), bits.join(",")))
            .collect();
        fields.join(",")
    };
    let rules = |operations: &dyn Fn(usize) -> String| {
        let rules: Vec<_> = (0..1024)
            .map(|index| {
                format!(
                    r#"{{"mask":"0xffff0000","value":"0x{:x}","ops":[{}]}}"#,
                    index << 16,
                    operations(index)
                )
            })
            .collect();
        rules.join(",")
    };
    // The last field takes the longest to find.
    let operation = format!(
        r#"{{"name":"{}","args":[{{"field":"{}"}}]}}"#,
        "O".repeat(24),
        field(63)
    );
    let operations = [operation.as_str(); 8].join(",");
    let entries = |value: &dyn Fn(usize) -> String| {
        let entries: Vec<_> = (0..4096)
            .map(|index| format!(r#""{index}":"{}""#, value(index)))
            .collect();
        entries.join(",")
    };
    let map: Vec<_> = (0..1024)
        .map(|index| format!(r#"{{"record":{index},"count":1,"address":"0x{index:x}"}}"#))
        .collect();
    let values = profile(&fields(32), "", &rules(&|_| operations.clone()), "");
    let tables = profile(
        &fields(32),
        &format!(r#""names":{{{}}}"#, entries(&|_| "N".repeat(24))),
        &rules(&|_| {
            let part = format!(
                r#"{{"name":{{"field":"{0}","table":"names"}},
                "target":{{"kind":"jump","field":"{0}","table":"entries"}}}}"#,
                field(63)
            );
            [part.as_str(), part.as_str()].join(",")
        }),
        &format!(
            r#","addresses":{{"bits":32,"map":[{}],"tables":{{"entries":{{{}}}}}}}"#,
            map.join(","),
            entries(&|index| format!("0x{:x}", index % 1024))
        ),
    );
    vec![("operations", values), ("tables", tables)]
}

/// #1505: a profile at the limits has a page of 256 rows, and a mistake at its
/// end is named with its place. The next page is a short run again.
#[test]
fn a_profile_at_the_limits_lists_its_pages_within_the_budget() {
    let bytes: Vec<u8> = (0..512_u32)
        .flat_map(|index| ((1023 - index) << 16 | index).to_le_bytes())
        .collect();
    for (name, profile) in largest_profiles() {
        assert!(profile.len() <= 1024 * 1024, "{name}: {}", profile.len());
        let mut listing = Listing::start(&profile, &bytes, 0);
        let report = listing.run();
        assert_eq!(records(&report.unwrap()).len(), 256, "{name}");
        assert_eq!(records(&listing.key("F5")).len(), 256, "{name}");
        assert!(listing.analysis.used < MAX_FUEL / 2, "{name}");
        let wrong = profile.replace("\"value\":\"0x3ff0000\"", "\"value\":\"0x3ff0001\"");
        assert_ne!(wrong, profile);
        let refused = Listing::start(&wrong, &bytes, 0).run();
        assert_eq!(
            refused.err(),
            Some(Rejection::Refused(
                "$.rules[1023].value: it has bits outside the mask".into()
            )),
            "{name}"
        );
    }
}

#[test]
fn words_that_differ_in_a_high_bit_decode_apart() {
    let profile = r#"{"schema":1,"id":"w","revision":"1",
        "record":{"bytes":8,"bits":64,"endian":"big"},"fields":{},
        "rules":[
          {"mask":"0xffffffffffffffff","value":"0x8000000000000001","ops":[{"name":"HIGH"}]},
          {"mask":"0xffffffffffffffff","value":"0x4000000000000001","ops":[{"name":"LOW"}]}]}"#;
    let bytes: Vec<u8> = [0x8000_0000_0000_0001_u64, 0x4000_0000_0000_0001, 1]
        .into_iter()
        .flat_map(u64::to_be_bytes)
        .collect();
    let expected = ["HIGH", "LOW", "#UNK ; word 0x1"];
    let plugin = plugin();
    let setup = configure(&plugin, profile).unwrap();
    let rows = decode(&plugin, &setup, &bytes, 0);
    assert_eq!(rows.iter().map(listed).collect::<Vec<_>>(), expected);
    let (_, report) = Listing::open(profile, &bytes, 0);
    for ((row, _), expected) in records(&report).iter().zip(expected) {
        assert!(row.ends_with(expected), "{row}");
    }
}

#[test]
fn a_profile_of_the_largest_size_decodes_within_the_budget() {
    // A rule for every word. The file is read once, and a batch reads its
    // short form.
    let rules: Vec<_> = (0..960)
        .map(|word| {
            format!(
                r#"{{"mask":"0xFFFFFF","value":"0x{word:X}","ops":[{{"name":"WORD {word}"}}]}}"#
            )
        })
        .collect();
    let large = format!(
        r#"{{"schema":1,"id":"large","revision":"1","fields":{{}},
        "record":{{"bytes":3,"endian":"big","bits":24}},"rules":[{}]}}"#,
        rules.join(",")
    );
    let room = MAX_DECODER_CONFIG_BYTES - large.len();
    assert!(room < MAX_DECODER_CONFIG_BYTES / 20, "{room}");
    let plugin = plugin();
    let setup = configure(&plugin, &large).unwrap();
    // The last rules take the longest to find.
    let words: Vec<_> = (960 - 64..960_u32)
        .flat_map(|word| word.to_be_bytes().into_iter().skip(1))
        .collect();
    let rows = decode(&plugin, &setup, &words, 0);
    assert_eq!(rows.len(), 64);
    assert_eq!(rows[63].text, "WORD 959");
}
