use super::*;

fn space(bits: u8) -> ContributedAddressSpace {
    ContributedAddressSpace {
        name: ContributedName::architecture("banked-map", "cpu").unwrap(),
        title: "Toy CPU".into(),
        address_bits: bits,
        signatures: Vec::new(),
        code: None,
        label: None,
    }
}

fn range(start: u64, end: u64, slot: Option<usize>, file: Option<u64>) -> MapRange {
    MapRange {
        start,
        end,
        slot,
        file: file.map(FileOffset::new),
        access: RangeAccess {
            read: true,
            ..RangeAccess::default()
        },
    }
}

fn bank(slot: usize, bank: usize, file: u64, length: u64) -> MapBank {
    MapBank {
        slot,
        bank,
        file: FileOffset::new(file),
        length,
        name: format!("Bank {bank}"),
    }
}

/// RAM at 0000, one switchable slot of two banks at 8000, a fixed bank at
/// F000 and its mirror at E000.
fn toy() -> AddressMap {
    AddressMap {
        ranges: vec![
            range(0x0000, 0x07ff, None, None),
            range(0x8000, 0x8fff, Some(0), Some(0x1010)),
            range(0xf000, 0xffff, None, Some(0x0010)),
        ],
        slots: vec![MapSlot {
            slot: 0,
            name: "Switchable".into(),
            banks: 2,
        }],
        banks: vec![bank(0, 0, 0x1010, 0x1000), bank(0, 1, 0x2010, 0x1000)],
        mirrors: vec![MapMirror {
            start: 0xe000,
            end: 0xefff,
            of: 0xf000,
        }],
        vectors: vec![
            MapVector {
                address: 0xf008,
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
}

fn check(map: &AddressMap, banks: &BankSelection) -> Result<(), &'static str> {
    let space = space(16);
    check_map(
        &MapRequest {
            space: &space,
            document_len: 0x3010,
            banks,
        },
        map,
    )
}

#[test]
fn the_processor_of_a_map_belongs_to_its_decoder() {
    let decoder = |name| ContributedName::parse_architecture(name).unwrap();
    let profile = |name| MapCpu::Profile(ContributedName::parse_profile(name).unwrap());
    let own = Some(decoder("banked-map.6502"));
    let without = Err("a C record needs a code= line");
    let foreign = Err("a C record names a processor of another decoder than the code= line");
    for (code, cpu, expected) in [
        (None, MapCpu::Default, Ok(())),
        (own, MapCpu::Default, Ok(())),
        (own, MapCpu::Other, Ok(())),
        (own, profile("banked-map.6502.nmos"), Ok(())),
        (own, profile("banked-map.z80.nmos"), foreign),
        (own, profile("other.6502.nmos"), foreign),
        (None, MapCpu::Other, without),
        (None, profile("banked-map.6502.nmos"), without),
    ] {
        let space = ContributedAddressSpace {
            code: code.map(MapCode::contributed),
            ..space(16)
        };
        let request = MapRequest {
            space: &space,
            document_len: 0x3010,
            banks: &BankSelection::default(),
        };
        let map = AddressMap { cpu, ..toy() };
        assert_eq!(check_map(&request, &map), expected, "{code:?} {cpu:?}");
    }
}

#[test]
fn a_map_names_a_decoder_of_the_editor_with_its_version() {
    let arm = |mode, arm_revision| Ok(MapCode { mode, arm_revision });
    for (text, expected) in [
        ("arm:armv4t", arm(DecodeMode::Arm, Some(ArmRevision::V4T))),
        ("thumb:armv7", arm(DecodeMode::Thumb, Some(ArmRevision::V7))),
        ("arm", arm(DecodeMode::Arm, None)),
        ("x86-16", arm(DecodeMode::X86_16, None)),
    ] {
        assert_eq!(MapCode::parse_built_in(text), expected, "{text}");
    }
    for (text, expected) in [
        ("", "after hiewbie. comes"),
        ("x86", "after hiewbie. comes"),
        ("arm64", "after hiewbie. comes"),
        ("gba.arm", "after hiewbie. comes"),
        ("arm:", "expected armv4t"),
        ("arm:armv9", "expected armv4t"),
        ("aarch64:armv8", "aarch64 has no version of ARM"),
    ] {
        let error = MapCode::parse_built_in(text).unwrap_err();
        assert!(error.contains(expected), "{text}: {error}");
    }
    // A C record names a processor of the plugin, and a decoder of the editor has none.
    let code = MapCode::parse_built_in("arm:armv4t").ok();
    let space = ContributedAddressSpace { code, ..space(16) };
    for (cpu, fits) in [
        (MapCpu::Default, true),
        (MapCpu::Other, true),
        (
            MapCpu::Profile(ContributedName::parse_profile("banked-map.6502.nmos").unwrap()),
            false,
        ),
    ] {
        let request = MapRequest {
            space: &space,
            document_len: 0x3010,
            banks: &BankSelection::default(),
        };
        let map = AddressMap { cpu, ..toy() };
        assert_eq!(check_map(&request, &map).is_ok(), fits, "{cpu:?}");
    }
}

#[test]
fn a_map_resolves_ranges_mirrors_and_banks() {
    let map = toy();
    assert_eq!(check(&map, &BankSelection::default()), Ok(()));
    assert_eq!(map.resolve(0xf000), Resolved::File(FileOffset::new(0x10)));
    assert_eq!(map.resolve(0xe123), Resolved::File(FileOffset::new(0x133)));
    assert_eq!(map.resolve(0x8001), Resolved::File(FileOffset::new(0x1011)));
    assert_eq!(map.resolve(0x0100), Resolved::NoFile);
    assert_eq!(map.resolve(0x4000), Resolved::Unmapped);
    assert_eq!(map.resolve(0x1_0000), Resolved::Unmapped);

    // A range wins over a mirror, unless the user looks through the mirror.
    let offset = FileOffset::new(0x133);
    assert_eq!(map.address_of(offset, None), Some(0xf123));
    assert_eq!(map.address_of(offset, Some(0xe000)), Some(0xe123));
    assert_eq!(map.address_of(offset, Some(0xf000)), Some(0xf123));
    assert_eq!(map.address_of(offset, Some(0x8000)), Some(0xf123));
    assert_eq!(map.address_of(FileOffset::new(0x2010), None), None);
    assert_eq!(map.address_of(FileOffset::new(0x0f), None), None);

    assert_eq!(map.window_start(0xe555), Some(0xe000));
    assert_eq!(map.window_start(0x8555), Some(0x8000));
    assert_eq!(map.window_start(0x4000), None);
    assert_eq!(map.window_slot(0x8555), Some(0));
    assert_eq!(map.window_slot(0xe555), None);
    assert_eq!(map.room(0x8ffe), Some(2));
    assert_eq!(map.room(0xefff), Some(1));
    assert_eq!(map.room(0x4000), None);

    assert_eq!(map.current_bank(0), Some(0));
    assert_eq!(map.hidden_bank_at(0x2400).map(|bank| bank.bank), Some(1));
    assert_eq!(map.hidden_bank_at(0x1400), None);
    assert_eq!(map.next_mapped_offset(0), Some(0x10));
    assert_eq!(map.next_mapped_offset(0x10), Some(0x11));
    assert_eq!(map.next_mapped_offset(0x2010), None);
    assert_eq!(map.entry().map(|vector| vector.address), Some(0xf000));
    assert_eq!(
        map.banks_of(0).map(|bank| bank.bank).collect::<Vec<_>>(),
        [0, 1]
    );
}

#[test]
fn the_host_rejects_every_inconsistent_map() {
    let selected = {
        let mut banks = BankSelection::default();
        banks[0] = Some(1);
        banks
    };
    let none = BankSelection::default();
    let cases: Vec<(AddressMap, &BankSelection, &str)> = vec![
        (AddressMap::default(), &none, "no range"),
        (
            AddressMap {
                ranges: vec![
                    range(0x8000, 0x8fff, None, None),
                    range(0x8fff, 0x9000, None, None),
                ],
                ..AddressMap::default()
            },
            &none,
            "must not overlap",
        ),
        (
            AddressMap {
                ranges: vec![
                    range(0x9000, 0x9fff, None, None),
                    range(0x8000, 0x8fff, None, None),
                ],
                ..AddressMap::default()
            },
            &none,
            "sorted",
        ),
        (
            AddressMap {
                ranges: vec![range(0x9000, 0x8fff, None, None)],
                ..AddressMap::default()
            },
            &none,
            "ends before it starts",
        ),
        (
            AddressMap {
                ranges: vec![range(0xf000, 0x1_0fff, None, None)],
                ..AddressMap::default()
            },
            &none,
            "address bits",
        ),
        (
            AddressMap {
                ranges: vec![range(0xf000, 0xffff, None, Some(0x2011))],
                ..AddressMap::default()
            },
            &none,
            "past the end of the document",
        ),
        (
            AddressMap {
                ranges: vec![range(0, u64::MAX, None, Some(0))],
                ..AddressMap::default()
            },
            &none,
            "address bits",
        ),
        (
            AddressMap {
                mirrors: vec![MapMirror {
                    start: 0xa000,
                    end: 0xafff,
                    of: 0x4000,
                }],
                ..toy()
            },
            &none,
            "inside one range",
        ),
        (
            AddressMap {
                mirrors: vec![MapMirror {
                    start: 0xa000,
                    end: 0xa800,
                    of: 0x0000,
                }],
                ..toy()
            },
            &none,
            "inside one range",
        ),
        (
            AddressMap {
                mirrors: vec![MapMirror {
                    start: 0x8800,
                    end: 0x88ff,
                    of: 0xf000,
                }],
                ..toy()
            },
            &none,
            "overlaps a range",
        ),
        (
            AddressMap {
                mirrors: vec![
                    MapMirror {
                        start: 0xe000,
                        end: 0xe0ff,
                        of: 0xf000,
                    },
                    MapMirror {
                        start: 0xe080,
                        end: 0xe1ff,
                        of: 0xf000,
                    },
                ],
                ..toy()
            },
            &none,
            "mirrors must be sorted",
        ),
        (
            AddressMap {
                mirrors: vec![MapMirror {
                    start: 0xe000,
                    end: 0xefff,
                    of: u64::MAX,
                }],
                ..toy()
            },
            &none,
            "refers past",
        ),
        (
            AddressMap {
                slots: Vec::new(),
                banks: Vec::new(),
                ..toy()
            },
            &none,
            "names a slot without an S record",
        ),
        (
            AddressMap {
                banks: vec![bank(0, 0, 0x1010, 0x1000)],
                ..toy()
            },
            &none,
            "a B record for each of its banks",
        ),
        (
            AddressMap {
                banks: vec![bank(0, 0, 0x1010, 0x1000), bank(0, 2, 0x2010, 0x1000)],
                ..toy()
            },
            &none,
            "bank number is not less",
        ),
        (
            AddressMap {
                banks: vec![bank(0, 0, 0x1010, 0x1000), bank(0, 0, 0x2010, 0x1000)],
                ..toy()
            },
            &none,
            "the same bank",
        ),
        (
            AddressMap {
                banks: vec![bank(0, 0, 0x1010, 0x1000), bank(0, 1, 0x2010, 0x1001)],
                ..toy()
            },
            &none,
            "past the end of the document",
        ),
        (
            AddressMap {
                banks: vec![bank(0, 0, 0x1010, 0x800), bank(0, 1, 0x2010, 0x1000)],
                ..toy()
            },
            &none,
            "inside one of its banks",
        ),
        // The user selected bank 1; the reply still shows bank 0.
        (toy(), &selected, "the bank that the user selected"),
        (
            AddressMap {
                vectors: vec![
                    MapVector {
                        address: 0xf000,
                        name: "RESET".into(),
                        entry: true,
                    },
                    MapVector {
                        address: 0xf008,
                        name: "OTHER".into(),
                        entry: true,
                    },
                ],
                ..toy()
            },
            &none,
            "more than one vector is the entry",
        ),
        (
            AddressMap {
                vectors: vec![MapVector {
                    address: 0x1_0000,
                    name: "FAR".into(),
                    entry: false,
                }],
                ..toy()
            },
            &none,
            "vector does not fit",
        ),
        (
            AddressMap {
                vectors: vec![MapVector {
                    address: 0xf000,
                    name: "TWO WORDS".into(),
                    entry: false,
                }],
                ..toy()
            },
            &none,
            "without spaces",
        ),
        (
            AddressMap {
                slots: vec![MapSlot {
                    slot: 16,
                    name: "Far".into(),
                    banks: 2,
                }],
                ..toy()
            },
            &none,
            "more than 15",
        ),
        (
            AddressMap {
                slots: vec![MapSlot {
                    slot: 0,
                    name: "Bad\u{7}".into(),
                    banks: 2,
                }],
                ..toy()
            },
            &none,
            "slot name",
        ),
        (
            AddressMap {
                ranges: (0..257)
                    .map(|index| range(index * 16, index * 16 + 15, None, None))
                    .collect(),
                ..AddressMap::default()
            },
            &none,
            "more than 256",
        ),
        (
            AddressMap {
                vectors: (0..65)
                    .map(|index| MapVector {
                        address: 0xf000 + index,
                        name: format!("V{index}"),
                        entry: false,
                    })
                    .collect(),
                ..toy()
            },
            &none,
            "more than 64 vectors",
        ),
    ];
    for (map, banks, expected) in cases {
        let result = check(&map, banks);
        assert!(
            result.is_err_and(|problem| problem.contains(expected)),
            "{expected}: {result:?}"
        );
    }
    // A selection of a bank that the reply does not have is not the
    // plugin's fault; the host drops it.
    let mut missing = BankSelection::default();
    missing[0] = Some(7);
    missing[3] = Some(0);
    assert_eq!(check(&toy(), &missing), Ok(()));
    let mut shown = toy();
    shown.ranges[1].file = Some(FileOffset::new(0x2010));
    assert_eq!(check(&shown, &selected), Ok(()));
    assert_eq!(shown.current_bank(0), Some(1));
}

#[test]
fn access_and_choices_have_one_spelling() {
    for (text, expected) in [("-", "-"), ("r", "r"), ("rx", "rx"), ("rwx", "rwx")] {
        assert_eq!(text.parse::<RangeAccess>().unwrap().to_string(), expected);
    }
    for wrong in ["", "xr", "rr", "q", "r-"] {
        assert!(wrong.parse::<RangeAccess>().is_err(), "{wrong}");
    }
    assert_eq!("auto".parse(), Ok(MapChoice::Auto));
    assert_eq!("none".parse(), Ok(MapChoice::Off));
    let named: MapChoice = "banked-map.cpu".parse().unwrap();
    assert_eq!(named.to_string(), "banked-map.cpu");
    assert!("banked-map".parse::<MapChoice>().is_err());
    assert!(valid_vector_name("IRQ/BRK"));
    assert!(!valid_vector_name("A B"));
    assert!(!valid_vector_name(&"V".repeat(17)));
    assert!(valid_map_name("Switchable ROM"));
    assert!(!valid_map_name(" ROM"));
}
