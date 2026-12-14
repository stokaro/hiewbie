//! Original hand-encoded fixtures for the public, opt-in ABI execution boundary.

use super::*;
use hiewbie_core::extensions::{Artifact, pack};

const SOURCE: &str =
    "hiewbie-extension 4\nkind=plugin\nid=probe\nname=Probe fixture\nversion=1\ninput=window\n";
const COMMAND: &str = "command=run:-:Run:Run fixture\nplacement=run:index\napplies=run:document\n";

fn prepared(guest: &Guest, source: &str) -> Plugin {
    let bytes = pack(source, Some(&guest.encode())).unwrap();
    let Descriptor::Analysis(manifest) = Artifact::parse(&bytes).unwrap().descriptor else {
        panic!("expected plugin");
    };
    Plugin::load(&bytes, &manifest).unwrap()
}

#[test]
fn explicit_probe_reports_abi_and_reuses_invocation_contracts() {
    for (abi, source) in [
        (ABI, SOURCE.to_owned()),
        (INTEGRATED_ABI, format!("{SOURCE}{COMMAND}")),
    ] {
        let plugin = prepared(
            &Guest {
                abi,
                ..Guest::returning(0)
            },
            &source,
        );
        assert_eq!(plugin.probe_abi(), Ok(abi));
        assert_eq!(plugin.abi(), None);
        assert_eq!(
            plugin.analyze(&[1], Access::Read, &AtomicBool::new(false)),
            Ok(Report::default())
        );
    }
    for abi in [-1, 0, 3, i32::MAX] {
        let plugin = prepared(
            &Guest {
                abi,
                ..Guest::analyze(&[0x00])
            },
            SOURCE,
        );
        let error = plugin.probe_abi().unwrap_err();
        assert_eq!(error, AbiProbeError::UnsupportedVersion(abi));
        assert_eq!(error.abi(), Some(abi));
        assert_eq!(
            plugin.analyze(&[1], Access::Read, &AtomicBool::new(false)),
            Err(Rejection::UnsupportedVersion(abi))
        );
    }
    let two_commands = format!(
        "{SOURCE}command=one:-:One:First command\ncommand=two:-:Two:Second command\nplacement=one:index\nplacement=two:index\napplies=one:document\napplies=two:document\n"
    );
    let cases = [
        (
            Guest {
                abi: INTEGRATED_ABI,
                ..Guest::analyze(&[0x00])
            },
            SOURCE.to_owned(),
            "plugin ABI 2 needs contributed command declarations",
        ),
        (
            Guest::analyze(&[0x00]),
            two_commands,
            "integrated commands and resident views require plugin ABI 2",
        ),
        (
            Guest {
                imports: vec![("hiewbie", "context", 10)],
                ..Guest::analyze(&[0x00])
            },
            format!("{SOURCE}{COMMAND}"),
            "hiewbie.invocation and hiewbie.context require plugin ABI 2",
        ),
    ];
    for (guest, source, reason) in cases {
        let plugin = prepared(&guest, &source);
        let error = plugin.probe_abi().unwrap_err();
        assert_eq!(
            error,
            AbiProbeError::Incompatible {
                abi: guest.abi,
                reason
            }
        );
        assert_eq!(error.abi(), Some(guest.abi));
        assert_eq!(
            plugin.analyze(&[1], Access::Read, &AtomicBool::new(false)),
            Err(Rejection::Manifest(reason))
        );
    }
}

#[test]
fn explicit_probe_calls_no_other_entry_point() {
    let guest = Guest {
        abi: INTEGRATED_ABI,
        input_body: Some(vec![0x00]),
        output_body: Some(vec![0x00]),
        event: Some(vec![0x00]),
        update: Some(vec![0x00]),
        ..Guest::analyze(&[0x00])
    };
    let source = format!("{SOURCE}{COMMAND}view=map:run:Map:map\nsubscribe=map:cursor\n");
    let plugin = prepared(&guest, &source);
    assert_eq!(plugin.probe_abi(), Ok(INTEGRATED_ABI));
    assert_eq!(
        plugin.analyze(&[1], Access::Read, &AtomicBool::new(false)),
        Err(Rejection::Trap)
    );
}

#[test]
fn probes_discard_guest_state_and_do_not_affect_later_analysis() {
    // Increment memory[0] and return it as the ABI. Reusing an instance would
    // return 2 on its next call and fail this ABI 1 manifest's contract.
    let guest = Guest {
        abi_body: Some(vec![
            0x41, 0, 0x41, 0, 0x2d, 0, 0, 0x41, 1, 0x6a, 0x3a, 0, 0, 0x41, 0, 0x2d, 0, 0,
        ]),
        ..Guest::returning(0)
    };
    let plugin = prepared(&guest, SOURCE);
    for _ in 0..3 {
        assert_eq!(plugin.probe_abi(), Ok(ABI));
        assert_eq!(plugin.abi(), None);
    }
    assert_eq!(
        plugin.analyze(&[1], Access::Read, &AtomicBool::new(false)),
        Ok(Report::default())
    );
    assert_eq!(plugin.probe_abi(), Ok(ABI));
}

#[test]
fn probe_bounds_table_allocation_and_growth() {
    let max = MAX_ABI_PROBE_TABLE_ELEMENTS as u32;
    for tables in [vec![max + 1], vec![1, 1]] {
        let plugin = prepared(
            &Guest {
                tables,
                ..Guest::returning(0)
            },
            SOURCE,
        );
        assert_eq!(plugin.probe_abi(), Err(AbiProbeError::ResourceLimit));
    }
    assert_eq!(
        prepared(
            &Guest {
                tables: vec![max],
                ..Guest::returning(0)
            },
            SOURCE
        )
        .probe_abi(),
        Ok(ABI)
    );
    for (growth, expected) in [(max - 1, Ok(ABI)), (max, Err(AbiProbeError::ResourceLimit))] {
        let mut abi = vec![0xd0, 0x70]; // ref.null func
        abi.extend(i32_const(growth as i32));
        abi.extend([0xfc, 15, 0, 0x1a]); // table.grow 0; drop
        abi.extend(i32_const(ABI));
        let guest = Guest {
            tables: vec![1],
            abi_body: Some(abi),
            ..Guest::returning(0)
        };
        assert_eq!(prepared(&guest, SOURCE).probe_abi(), expected);
    }
}

#[test]
fn probe_bounds_memory_growth_and_distinguishes_traps() {
    let pages = (MAX_MEMORY_BYTES / 65536) as i32;
    assert_eq!(
        prepared(
            &Guest {
                memory: (pages as u32, None),
                ..Guest::returning(0)
            },
            SOURCE
        )
        .probe_abi(),
        Ok(ABI)
    );
    for (growth, expected) in [
        (pages - 1, Ok(ABI)),
        (pages, Err(AbiProbeError::ResourceLimit)),
    ] {
        let mut abi = i32_const(growth);
        abi.extend([0x40, 0, 0x1a]); // memory.grow 0; drop
        abi.extend(i32_const(ABI));
        let guest = Guest {
            memory: (1, None),
            abi_body: Some(abi),
            ..Guest::returning(0)
        };
        assert_eq!(prepared(&guest, SOURCE).probe_abi(), expected);
    }
    let plugin = prepared(
        &Guest {
            abi_body: Some(vec![0x00]),
            ..Guest::returning(0)
        },
        SOURCE,
    );
    assert_eq!(plugin.probe_abi(), Err(AbiProbeError::Trap));
    assert_eq!(plugin.abi(), None);
    // Valid Wasm may contain an active segment that does not fit memory.
    let plugin = prepared(
        &Guest {
            data: vec![0; 65537],
            ..Guest::returning(0)
        },
        SOURCE,
    );
    assert_eq!(plugin.probe_abi(), Err(AbiProbeError::Instantiation));
}

#[test]
fn explicit_probe_has_a_fixed_fuel_budget_even_for_long_running_guests() {
    for long in [false, true] {
        let guest = Guest {
            abi_body: Some(Guest::spin().analyze),
            imports: if long {
                vec![("hiewbie", "progress", 6)]
            } else {
                Vec::new()
            },
            ..Guest::returning(0)
        };
        let source = if long {
            format!("{SOURCE}run=long\n")
        } else {
            SOURCE.to_owned()
        };
        assert_eq!(
            prepared(&guest, &source).probe_abi(),
            Err(AbiProbeError::Fuel)
        );
    }
}

fn importing(field: &'static str, ty: u8) -> (Guest, String) {
    let mut guest = Guest {
        imports: vec![("hiewbie", field, ty)],
        ..Guest::returning(0)
    };
    let declarations = match field {
        "document_len" | "cursor" | "read" => "",
        "view_columns" | "view_rows" | "view_column" => "reads=view\n",
        "context" | "invocation" => {
            guest.abi = INTEGRATED_ABI;
            COMMAND
        }
        "load" | "store" => "storage=private\n",
        "emit" => "output=bytes\n",
        "names" => "reads=names\n",
        "image" => "reads=image\n",
        "progress" => "run=long\n",
        "show" => {
            guest.imports.push(("hiewbie", "progress", 6));
            "run=long\n"
        }
        "argument" => "argument=value:text:Value:\n",
        "read_argument" => {
            guest.imports.push(("hiewbie", "argument", 7));
            "argument=file:large-file:File:\n"
        }
        "call" | "reply" => "uses=fixture-service:1\n",
        "request" => "http=https://example.com\n",
        "response" => {
            guest.imports.push(("hiewbie", "request", 3));
            "http=https://example.com\n"
        }
        "execute" => "program=fixture-program\n",
        "replace" => "capability=resize\n",
        _ => panic!("unknown fixture import"),
    };
    let mut source = format!("{SOURCE}{declarations}");
    if matches!(field, "document_len" | "cursor" | "read") {
        source = source.replace("input=window", "input=document");
    }
    let params: &[u8] = match ty {
        0 | 4 => &[],
        3 | 6 => &[0x41, 0x41],
        5 => &[0x42, 0x41, 0x41],
        7 => &[0x41, 0x41, 0x41],
        8 => &[0x42, 0x42, 0x41, 0x41],
        9 => &[0x41, 0x42, 0x41, 0x41],
        10 => &[0x41],
        _ => panic!("unknown fixture type"),
    };
    let mut abi = Vec::new();
    for opcode in params {
        abi.extend([*opcode, 0]);
    }
    abi.extend([0x10, 0]); // call the imported function
    if !matches!(ty, 6 | 8) {
        abi.push(0x1a);
    }
    abi.extend(i32_const(guest.abi));
    guest.abi_body = Some(abi);
    (guest, source)
}

#[test]
fn every_host_import_traps_during_probing_but_unused_imports_can_link() {
    for (field, ty) in [
        ("document_len", 4),
        ("cursor", 4),
        ("view_columns", 0),
        ("view_rows", 0),
        ("view_column", 0),
        ("context", 10),
        ("invocation", 3),
        ("read", 5),
        ("load", 3),
        ("store", 6),
        ("emit", 6),
        ("progress", 6),
        ("show", 6),
        ("argument", 7),
        ("read_argument", 9),
        ("names", 7),
        ("image", 7),
        ("call", 7),
        ("reply", 3),
        ("request", 3),
        ("response", 3),
        ("execute", 7),
        ("replace", 8),
    ] {
        let (mut guest, source) = importing(field, ty);
        assert_eq!(
            prepared(&guest, &source).probe_abi(),
            Err(AbiProbeError::HostCall {
                module: "hiewbie".into(),
                name: field.into()
            }),
            "{field}"
        );
        guest.abi_body = None;
        assert_eq!(
            prepared(&guest, &source).probe_abi(),
            Ok(guest.abi),
            "{field}"
        );
    }
    let (mut guest, source) = importing("view_columns", 0);
    guest.imports.push(("hiewbie", "view_columns", 0));
    guest.abi_body = Some(vec![0x10, 1, 0x1a, 0x41, 1]);
    assert_eq!(
        prepared(&guest, &source).probe_abi(),
        Err(AbiProbeError::HostCall {
            module: "hiewbie".into(),
            name: "view_columns".into()
        })
    );
    guest.abi_body = None;
    assert_eq!(prepared(&guest, &source).probe_abi(), Ok(ABI));
}
