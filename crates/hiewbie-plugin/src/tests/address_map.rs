//! The address-map point: load checks, reply records, bank context and the
//! call budget.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hiewbie_core::address_map::{
    AddressMap, AddressMaps, BankSelection, MapBank, MapCode, MapCpu, MapMirror, MapRange,
    MapRequest, MapSlot, MapVector, RangeAccess,
};
use hiewbie_core::extensions::{
    AddressSpaceDeclaration, CodeDeclaration, Contribution, ContributionPoint, Contributions,
    DecoderDeclaration, DecoderProfile, Signature,
};
use hiewbie_core::instructions::ContributedName;

use super::*;

/// One 16-bit address space.
fn contributions() -> Contributions {
    Contributions {
        points: vec![Contribution {
            point: ContributionPoint::AddressMap,
            version: 2,
        }],
        decoders: Vec::new(),
        address_space: Some(AddressSpaceDeclaration {
            id: "cpu".into(),
            name: "Toy CPU".into(),
            address_bits: 16,
            code: None,
            label: None,
        }),
    }
}

/// An ABI 2 map whose `hiewbie_map` runs `body`. It imports the document
/// functions as 0 to 2.
fn mapping(body: Vec<u8>) -> Guest {
    Guest {
        abi: INTEGRATED_ABI,
        map: Some(body),
        imports: READS.to_vec(),
        manifest_input: Input::Document,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    }
}

/// A map that always replies with `reply`.
fn replying(reply: &str) -> Guest {
    Guest {
        data: reply.as_bytes().to_vec(),
        ..mapping(i32_const(reply.len() as i32))
    }
}

fn still() -> Duration {
    Duration::ZERO
}

/// A header, a fixed bank for F000-FFFF and two banks for 8000-8FFF.
const DOCUMENT: u64 = 0x3010;

/// RAM at 0000, the switchable slot at 8000, a mirror at E000 and the fixed
/// bank at F000.
const TOY: &str = "R 0 2047 - - rw\n\
                   R 32768 36863 0 4112 rx\n\
                   R 61440 65535 - 16 rx\n\
                   S 0 Switchable ROM 2\n\
                   B 0 0 4112 4096 Bank 0\n\
                   B 0 1 8208 4096 Bank 1\n\
                   M 57344 61439 61440\n\
                   E 65530 NMI\n\
                   E 61440 RESET entry\n";

fn map_with(
    plugin: &Plugin,
    banks: &BankSelection,
    document: &mut Reader<'_>,
    clock: fn() -> Duration,
) -> Result<AddressMap, Rejection> {
    let space = plugin.address_space().unwrap().clone();
    plugin.map(
        &MapRequest {
            space: &space,
            document_len: DOCUMENT,
            banks,
        },
        document,
        clock,
    )
}

fn map(guest: &Guest) -> Result<AddressMap, Rejection> {
    map_with(
        &guest.load()?,
        &BankSelection::default(),
        &mut no_document,
        still,
    )
}

fn range(start: u64, end: u64, slot: Option<usize>, file: Option<u64>, access: &str) -> MapRange {
    MapRange {
        start,
        end,
        slot,
        file: file.map(FileOffset::new),
        access: access.parse().unwrap(),
    }
}

#[test]
fn a_map_reply_becomes_a_checked_map() {
    let plugin = replying(TOY).load().unwrap();
    assert_eq!(plugin.address_space().unwrap().name.as_str(), "follow.cpu");
    let map = map_with(&plugin, &BankSelection::default(), &mut no_document, still).unwrap();
    assert_eq!(
        map,
        AddressMap {
            ranges: vec![
                range(0, 0x7ff, None, None, "rw"),
                range(0x8000, 0x8fff, Some(0), Some(0x1010), "rx"),
                range(0xf000, 0xffff, None, Some(0x10), "rx"),
            ],
            slots: vec![MapSlot {
                slot: 0,
                name: "Switchable ROM".into(),
                banks: 2,
            }],
            banks: vec![
                MapBank {
                    slot: 0,
                    bank: 0,
                    file: FileOffset::new(0x1010),
                    length: 0x1000,
                    name: "Bank 0".into(),
                },
                MapBank {
                    slot: 0,
                    bank: 1,
                    file: FileOffset::new(0x2010),
                    length: 0x1000,
                    name: "Bank 1".into(),
                },
            ],
            mirrors: vec![MapMirror {
                start: 0xe000,
                end: 0xefff,
                of: 0xf000,
            }],
            vectors: vec![
                MapVector {
                    address: 0xfffa,
                    name: "NMI".into(),
                    entry: false,
                },
                MapVector {
                    address: 0xf000,
                    name: "RESET".into(),
                    entry: true,
                },
            ],
            notes: Vec::new(),
            cpu: MapCpu::Default,
        }
    );
    assert_eq!(
        RangeAccess::default().to_string(),
        "-",
        "a range without access is written as -"
    );
    // A fresh instance serves each call, without a newline at the end.
    let plugin = replying("R 0 255 - 0 r").load().unwrap();
    for _ in 0..2 {
        assert_eq!(
            map_with(&plugin, &BankSelection::default(), &mut no_document, still)
                .unwrap()
                .ranges
                .len(),
            1
        );
    }
}

#[test]
fn every_rule_of_a_map_reply_has_its_own_rejection() {
    let many_ranges: String = (0..257)
        .map(|index| format!("R {} {} - - r\n", index * 16, index * 16 + 15))
        .collect();
    let many_slots: String = (0..17).map(|slot| format!("S {slot} Slot 1\n")).collect();
    let many_banks: String = (0..1025)
        .map(|bank| format!("B 0 {bank} 16 1 B{bank}\n"))
        .collect();
    let many_vectors = format!(
        "R 0 255 - - r\n{}",
        (0..65)
            .map(|index| format!("E {index} V{index}\n"))
            .collect::<String>()
    );
    let cases: Vec<(String, &str)> = vec![
        // Ranges.
        (
            "R 256 511 - - r\nR 511 600 - - r\n".into(),
            "ranges must be sorted by address and must not overlap",
        ),
        (
            "R 256 511 - - r\nR 0 255 - - r\n".into(),
            "ranges must be sorted by address and must not overlap",
        ),
        ("R 512 511 - - r\n".into(), "a range ends before it starts"),
        (
            "R 61440 65536 - - r\n".into(),
            "a range does not fit the declared address bits",
        ),
        (
            "R 0 255 - 12200 r\n".into(),
            "a range extends past the end of the document",
        ),
        (
            "R 0 255 - 18446744073709551615 r\n".into(),
            "a range extends past the end of the document",
        ),
        (
            "R 0 255 - 0 r\nM 4096 4351 8192\n".into(),
            "a mirror does not refer to addresses inside one range",
        ),
        (
            "R 0 255 - 0 r\nM 4096 4351 128\n".into(),
            "a mirror does not refer to addresses inside one range",
        ),
        (
            "R 0 255 - 0 r\nM 128 300 0\n".into(),
            "a mirror overlaps a range",
        ),
        (
            "R 0 255 3 16 r\n".into(),
            "names a slot without an S record",
        ),
        (
            "R 0 4095 0 16 r\nS 0 Slot 2\nB 0 0 16 4096 A\n".into(),
            "a slot does not have a B record for each of its banks",
        ),
        (
            "R 0 4095 0 16 r\nS 0 Slot 1\nB 0 0 16 4096 A\nB 0 0 16 4096 A\n".into(),
            "the same bank",
        ),
        (
            "R 0 4095 0 16 r\nS 0 Slot 1\nB 0 0 16 13000 A\n".into(),
            "a bank has no bytes or extends past the end of the document",
        ),
        (
            "R 0 255 - - r\nE 65536 FAR\n".into(),
            "a vector does not fit the declared address bits",
        ),
        (
            "R 0 255 - - r\nE 0 A entry\nE 1 B entry\n".into(),
            "more than one vector is the entry",
        ),
        (many_ranges, "more than 256 ranges and mirrors"),
        (many_slots, "more than 16 slots"),
        (many_banks, "more than 1,024 banks"),
        (many_vectors, "more than 64 vectors"),
        // Records.
        (" \n".into(), "not R, S, B, M, E, N or C"),
        ("R 0 255 - - r\n\n".into(), "not R, S, B, M, E, N or C"),
        ("X 0 255\n".into(), "not R, S, B, M, E, N or C"),
        ("R 0 255 - r\n".into(), "expected R <start> <end>"),
        ("R 0 0xff - - r\n".into(), "not decimal"),
        ("R 00 255 - - r\n".into(), "not decimal"),
        ("R 0 255 - -1 r\n".into(), "not decimal"),
        ("R 0 18446744073709551616 - - r\n".into(), "not decimal"),
        ("R 0 255 - - xr\n".into(), "r, w and x in this order"),
        (
            "R 0 255 - - r\nM 1 2\n".into(),
            "expected M <start> <end> <of>",
        ),
        ("R 0 255 - - r\nS 0 2\n".into(), "expected S <slot> <name>"),
        (
            "R 0 255 - - r\nB 0 0 16 4096\n".into(),
            "expected B <slot> <bank>",
        ),
        (
            "R 0 255 - - r\nE 0 RESET now\n".into(),
            "expected E <address> <name>[ entry]",
        ),
    ];
    for (reply, expected) in cases {
        let rejection = map(&replying(&reply)).unwrap_err();
        assert!(
            matches!(rejection, Rejection::Mapped(problem) if problem.contains(expected)),
            "{reply:.60?}: {rejection}"
        );
        assert!(rejection.to_string().starts_with("invalid address map: "));
    }
    // An empty reply says that the plugin cannot map the file.
    for reply in ["", "\n"] {
        assert_eq!(map(&replying(reply)).unwrap(), AddressMap::default());
    }
    let mut invalid = b"R 0 255 - - r\nE 0 ".to_vec();
    invalid.push(0xff);
    let guest = Guest {
        data: invalid.clone(),
        ..mapping(i32_const(invalid.len() as i32))
    };
    assert_eq!(
        map(&guest),
        Err(Rejection::Mapped("the reply is not UTF-8"))
    );
    // A reply over 256 KiB is not read.
    let guest = mapping(i32_const(MAX_OUTPUT_BYTES as i32 + 1));
    assert_eq!(map(&guest), Err(Rejection::Output(REPORT_LENGTH)));
}

#[test]
fn named_parts_come_in_any_order_and_do_not_overlap() {
    let ranges = "R 0 255 - 4096 r\n";
    let reply = format!("N 512 8 Title\n{ranges}N 0 16 File header\nN 16 496 Trainer\n");
    let map_of_parts = map(&replying(&reply)).unwrap();
    let name = |offset| map_of_parts.note_at(offset).map(|note| note.name.as_str());
    for (offset, expected) in [
        (0, Some("File header")),
        (15, Some("File header")),
        (16, Some("Trainer")),
        (519, Some("Title")),
        (520, None),
    ] {
        assert_eq!(name(offset), expected, "{offset}");
    }
    let many: String = (0..65).map(|part| format!("N {part} 1 A\n")).collect();
    for (parts, expected) in [
        ("N 8 16 B\nN 0 9 A\n", "named parts must not overlap"),
        ("N 0 0 A\n", "a named part has no bytes"),
        ("N 12304 1 A\n", "extends past the end of the document"),
        ("N 18446744073709551615 2 A\n", "extends past the end"),
        ("N 0 1  A\n", "the name of a part must be 1 to 40"),
        ("N 0 1\n", "expected N <file offset> <length> <name>"),
        (many.as_str(), "more than 64 parts of the file"),
    ] {
        let refused = map(&replying(&format!("{ranges}{parts}"))).unwrap_err();
        assert!(refused.to_string().contains(expected), "{parts}: {refused}");
    }
}

#[test]
fn a_map_reply_can_name_the_processor_of_the_code_line() {
    let ranges = "R 0 255 - 4096 r\n";
    // The same module with a decoder that has two processors.
    let with_decoder = |reply: &str, code: Option<&str>| {
        let mut contributions = contributions();
        contributions.points.insert(
            0,
            Contribution {
                point: ContributionPoint::Decoder,
                version: 1,
            },
        );
        contributions.decoders = vec![DecoderDeclaration {
            elf_code: None,
            id: "toy".into(),
            name: "Toy".into(),
            longest: 2,
            alignment: 1,
            address_bits: 16,
            profiles: ["old", "new"]
                .map(|id| DecoderProfile {
                    id: id.into(),
                    name: id.to_uppercase(),
                })
                .to_vec(),
            machines: Vec::new(),
            odd: Vec::new(),
            bundle: None,
            context: None,
            config: None,
            unit: 1,
            pointer_unit: 1,
        }];
        contributions.address_space.as_mut().unwrap().code =
            code.map(|code| match code.strip_prefix("hiewbie.") {
                Some(name) => CodeDeclaration::BuiltIn(MapCode::parse_built_in(name).unwrap()),
                None => CodeDeclaration::Decoder(code.into()),
            });
        Guest {
            decode: Some(i32_const(0)),
            manifest_contributions: contributions,
            ..replying(&format!("{ranges}{reply}"))
        }
    };
    let profile = |text| MapCpu::Profile(ContributedName::parse_profile(text).unwrap());
    for (reply, expected) in [
        ("", MapCpu::Default),
        ("C new\n", profile("follow.toy.new")),
        ("C -\n", MapCpu::Other),
    ] {
        let map = map(&with_decoder(reply, Some("toy"))).unwrap();
        assert_eq!(map.cpu, expected, "{reply}");
    }
    for (reply, code, expected) in [
        ("C new\n", None, "a C record needs a code= line"),
        ("C -\n", None, "a C record needs a code= line"),
        ("C newer\n", Some("toy"), "names no cpu= line"),
        ("C NEW\n", Some("toy"), "expected C <profile> or C -"),
        ("C new old\n", Some("toy"), "expected C <profile> or C -"),
        ("C \n", Some("toy"), "expected C <profile> or C -"),
        ("C\n", Some("toy"), "a record is not"),
        (
            "C new\n",
            Some("hiewbie.arm:armv4t"),
            "a C record names a profile of the plugin",
        ),
        ("C new\nC new\n", Some("toy"), "two C records"),
        ("C -\nC new\n", Some("toy"), "two C records"),
    ] {
        let refused = map(&with_decoder(reply, code)).unwrap_err();
        assert!(refused.to_string().contains(expected), "{reply}: {refused}");
    }
}

#[test]
fn a_map_waits_for_a_busy_computer() {
    let plugin = replying(TOY).load().unwrap();
    let ask = |clock: fn() -> Duration| {
        map_with(&plugin, &BankSelection::default(), &mut no_document, clock)
    };
    let expected = ask(still);
    assert!(expected.is_ok(), "{expected:?}");
    set_wait(LONG_WAIT);
    assert_eq!(ask(slow_clock), expected);
    set_wait(MAX_RUN_TIME);
    assert_eq!(ask(slow_clock), Err(Rejection::Deadline(MAX_RUN_TIME)));
}

#[test]
fn a_map_that_traps_runs_too_long_or_calls_the_host_fails() {
    assert_eq!(map(&mapping(vec![0x00])), Err(Rejection::Trap));
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    assert_eq!(map(&mapping(spin.clone())), Err(Rejection::Fuel));
    static NOW: AtomicU64 = AtomicU64::new(0);
    fn jumping() -> Duration {
        Duration::from_secs(NOW.fetch_add(4, Ordering::Relaxed))
    }
    let plugin = mapping(spin).load().unwrap();
    let rejection = map_with(
        &plugin,
        &BankSelection::default(),
        &mut no_document,
        jumping,
    )
    .unwrap_err();
    assert_eq!(rejection, Rejection::Deadline(MAX_RUN_TIME));
    // A map may only read the document.
    let mut body = [i32_const(INPUT), i32_const(1), vec![0x10, 3]].concat();
    body.extend(i32_const(0));
    let mut imports = READS.to_vec();
    imports.push(("hiewbie", "progress", 6));
    let guest = Guest {
        imports,
        manifest_long: true,
        ..mapping(body)
    };
    assert_eq!(
        map(&guest),
        Err(Rejection::Manifest(
            "an address map can only read the document"
        ))
    );
}

#[test]
fn a_map_reads_the_document_and_sees_the_selected_banks() {
    // Read four bytes at offset 2 into memory at 4096, then reply with the
    // map of the bank that `hiewbie.context(CONTEXT_BANK)` names.
    let bank0 = "R 32768 36863 0 4112 rx\nS 0 Window 2\nB 0 0 4112 4096 A\nB 0 1 8208 4096 B\n";
    let bank1 = bank0.replacen("0 4112 rx", "0 8208 rx", 1);
    let at = 512;
    let choose = |first: i32, second: i32| {
        let mut body = i32_const(abi2::CONTEXT_BANK);
        body.extend([0x10, 3]);
        body.extend(i64_const(1));
        body.extend([0x51, 0x04, 0x7f]);
        body.extend(i32_const(second));
        body.push(0x05);
        body.extend(i32_const(first));
        body.push(0x0b);
        body
    };
    let mut body = i64_const(2);
    body.extend(i32_const(4096));
    body.extend(i32_const(4));
    body.extend([0x10, 2, 0x1a]);
    body.extend(choose(bank0.len() as i32, bank1.len() as i32));
    let mut data = bank0.as_bytes().to_vec();
    data.resize(at, b' ');
    data.extend(bank1.as_bytes());
    let mut imports = READS.to_vec();
    imports.push(("hiewbie", "context", 10));
    let guest = Guest {
        data,
        imports,
        output_body: Some(choose(0, at as i32)),
        ..mapping(body)
    };
    let plugin = guest.load().unwrap();
    let reads = std::cell::RefCell::new(Vec::new());
    let mut reader = |offset: u64, buffer: &mut [u8]| {
        reads.borrow_mut().push((offset, buffer.len()));
        buffer.fill(0xaa);
        Ok(())
    };
    let map = map_with(&plugin, &BankSelection::default(), &mut reader, still).unwrap();
    assert_eq!(map.current_bank(0), Some(0));
    let mut selected = BankSelection::default();
    selected[0] = Some(1);
    let map = map_with(&plugin, &selected, &mut reader, still).unwrap();
    assert_eq!(map.current_bank(0), Some(1));
    assert_eq!(*reads.borrow(), [(2, 4), (2, 4)]);
    // A reply that ignores the selection is the plugin's fault.
    let fixed = replying(bank0).load().unwrap();
    assert_eq!(
        map_with(&fixed, &selected, &mut no_document, still),
        Err(Rejection::Mapped(
            "a range of a slot does not show the bank that the user selected"
        ))
    );
    // A failed read ends the call.
    let mut failing = |_: u64, _: &mut [u8]| Err("disk gone".to_owned());
    assert_eq!(
        map_with(&plugin, &selected, &mut failing, still),
        Err(Rejection::Read("disk gone".into()))
    );
}

#[test]
fn map_exports_and_declarations_match_both_ways() {
    let missing = Guest {
        abi: INTEGRATED_ABI,
        imports: READS.to_vec(),
        manifest_input: Input::Document,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    };
    assert_eq!(
        missing.load().err(),
        Some(Rejection::Manifest(
            "an address-space= line needs a module that exports hiewbie_map"
        ))
    );
    let undeclared = Guest {
        manifest_contributions: Contributions::default(),
        ..replying(TOY)
    };
    assert_eq!(
        undeclared.load().err(),
        Some(Rejection::Manifest(
            "hiewbie_map needs contributes=address-map and an address-space= line"
        ))
    );
    let old = Guest {
        abi: ABI,
        ..replying(TOY)
    };
    assert_eq!(
        old.load().err(),
        Some(Rejection::Manifest(
            "contribution points require plugin ABI 2"
        ))
    );
    // `hiewbie_map` exported with the type of `hiewbie_input`.
    let mut module = replying(TOY).encode();
    let export = b"\x0bhiewbie_map\x00";
    let at = module
        .windows(export.len())
        .position(|window| window == export)
        .unwrap();
    module[at + export.len()] = 1;
    let manifest = AnalysisManifest {
        contributions: contributions(),
        ..manifest(Input::Document, false)
    };
    assert_eq!(
        Plugin::load_validated(&module, &manifest).err(),
        Some(Rejection::Manifest(
            "hiewbie_map takes (i64) and returns i32"
        ))
    );
    // Another plugin's space is not this one's.
    let plugin = replying(TOY).load().unwrap();
    let mut other = plugin.address_space().unwrap().clone();
    other.name =
        hiewbie_core::instructions::ContributedName::parse_architecture("other.cpu").unwrap();
    let request = MapRequest {
        space: &other,
        document_len: DOCUMENT,
        banks: &BankSelection::default(),
    };
    assert_eq!(
        plugin.map(&request, &mut no_document, still),
        Err(Rejection::Manifest(
            "the plugin does not declare this address space"
        ))
    );
}

#[test]
fn plugin_maps_drive_the_editor_and_report_failures_as_text() {
    let signature = Signature {
        offset: FileOffset::new(0),
        bytes: b"BNK1".to_vec(),
        any: 0,
    };
    let good = Arc::new(
        Guest {
            manifest_formats: vec![signature.clone()],
            ..replying(TOY)
        }
        .load()
        .unwrap(),
    );
    let plain = Arc::new(Guest::report("M nothing\n").load().unwrap());
    assert!(PluginAddressMaps::new([plain.clone()], still).is_none());
    let maps = PluginAddressMaps::new([plain, good], still).unwrap();
    assert_eq!(maps.spaces()[0].name.as_str(), "follow.cpu");
    assert_eq!(maps.spaces()[0].signatures, [signature]);

    let mut bytes = vec![0; DOCUMENT as usize];
    bytes[..4].copy_from_slice(b"BNK1");
    let mut editor = editor(bytes.clone());
    editor.set_address_maps(Some(Arc::new(maps)));
    editor.refresh_analysis();
    assert!(editor.address_map().is_some());
    editor
        .dispatch(hiewbie_core::Command::GotoDotted(0xe010))
        .unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x20));
    editor
        .dispatch(hiewbie_core::Command::SelectBank { slot: 0, bank: 1 })
        .unwrap_err();
    // The plugin ignores the selection, so the editor stops its map.
    assert_eq!(
        editor.address_map_problem(),
        Some(
            "the map of follow stopped for this document: invalid address map: a range of a slot does not show the bank that the user selected"
        )
    );
    assert!(editor.address_map().is_none());
    assert!(!editor.document().is_dirty());

    let failing = Arc::new(
        Guest {
            manifest_formats: vec![Signature {
                offset: FileOffset::new(0),
                bytes: b"BNK1".to_vec(),
                any: 0,
            }],
            ..mapping(vec![0x00])
        }
        .load()
        .unwrap(),
    );
    let mut editor = editor_with(bytes, failing);
    assert_eq!(
        editor.address_map_problem(),
        Some("the map of follow stopped for this document: module trapped")
    );
    assert!(
        editor
            .dispatch(hiewbie_core::Command::GotoDotted(0xf000))
            .is_err()
    );
}

fn editor_with(
    bytes: Vec<u8>,
    plugin: Arc<Plugin>,
) -> hiewbie_core::Editor<hiewbie_core::MemorySource> {
    let mut editor = editor(bytes);
    editor.set_address_maps(Some(Arc::new(
        PluginAddressMaps::new([plugin], still).unwrap(),
    )));
    editor.refresh_analysis();
    editor
}
