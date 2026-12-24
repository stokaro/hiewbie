//! The packed microcode plugin gives the rows of its vectors, reads only the
//! page that it shows and refuses a wrong profile.

use hiewbie_core::extensions::Artifact;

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
