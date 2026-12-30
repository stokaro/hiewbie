//! Decoders with a `config=` line: the configure call, the records of a batch
//! and the load checks.

use std::sync::Arc;

use hiewbie_core::extensions::{
    Contribution, ContributionPoint, Contributions, DecoderDeclaration,
};
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    DecodeRequest, DecoderSetup, Decoders, MAX_DECODER_CONFIG_BYTES, RecordWindow,
};

use super::*;
use crate::decoder::PluginDecoders;

fn still() -> Duration {
    Duration::ZERO
}

fn contributions() -> Contributions {
    Contributions {
        points: vec![Contribution {
            point: ContributionPoint::Decoder,
            version: 2,
        }],
        decoders: vec![DecoderDeclaration {
            elf_code: None,
            id: "words".into(),
            name: "Words".into(),
            longest: 8,
            alignment: 1,
            address_bits: 64,
            profiles: Vec::new(),
            machines: Vec::new(),
            odd: Vec::new(),
            bundle: None,
            context: None,
            config: Some(0),
            unit: 1,
            pointer_unit: 1,
        }],
        address_space: None,
    }
}

/// A plugin whose decoder needs a file. Both calls answer with `reply`.
fn guest(reply: &[u8]) -> Guest {
    let length = i32_const(reply.len() as i32);
    Guest {
        abi: INTEGRATED_ABI,
        data: reply.to_vec(),
        decode: Some(length.clone()),
        decode_two: true,
        decode_records: true,
        configure: Some(length),
        manifest_contributions: contributions(),
        manifest_arguments: vec![Argument {
            id: "table".into(),
            kind: ArgumentKind::File,
            label: "Word table".into(),
            default: String::new(),
            choices: Vec::new(),
            optional: false,
        }],
        ..Guest::returning(0)
    }
}

fn configure(guest: &Guest, file: &[u8]) -> Result<Result<DecoderSetup, String>, Rejection> {
    let plugin = guest.load()?;
    plugin.configure(&plugin.architectures()[0], file, still)
}

fn setup(record: u8, state: &[u8]) -> DecoderSetup {
    DecoderSetup {
        title: "Toy words".into(),
        record,
        state: state.to_vec(),
    }
}

#[test]
fn a_configure_reply_is_a_setup_or_a_reason() {
    let plugin = guest(b"C 2 Toy words\nany\x00bytes\n").load().unwrap();
    assert_eq!(
        plugin.architectures()[0].config.as_deref(),
        Some("Word table")
    );
    assert_eq!(
        configure(&guest(b"C 2 Toy words\nany\x00bytes\n"), b"file"),
        Ok(Ok(setup(2, b"any\x00bytes\n")))
    );
    assert_eq!(
        configure(&guest(b"C 8 Toy words\n"), b""),
        Ok(Ok(setup(8, b"")))
    );
    assert_eq!(
        configure(&guest(b"E line 3 has no value\n"), b"file"),
        Ok(Err("line 3 has no value".into()))
    );

    let form = "a configure reply is C <record bytes> <name> and a state, or E <reason>";
    let reason = "a refusal has a reason of 1 to 200 printable characters and no state";
    let long = format!("E {}\n", "x".repeat(201));
    for (reply, expected) in [
        (&b"C 2 Toy words"[..], form),
        (b"C 2\n", form),
        (b"C 300 Toy words\n", form),
        (b"C 02 Toy words\n", "a number in a record is not decimal"),
        (b"C \xff Toy\n", "the reply is not UTF-8"),
        (b"D 2 Toy words\n", form),
        (b"\n", form),
        (b"E \n", reason),
        (b"E no\nstate", reason),
        (b"E \x1b[2J\n", reason),
        (long.as_bytes(), reason),
    ] {
        assert_eq!(
            configure(&guest(reply), b"file"),
            Err(Rejection::Decoded(expected)),
            "{}",
            reply.escape_ascii()
        );
    }
}

#[test]
fn a_file_has_a_limit_and_a_call_has_a_budget() {
    let roomy = Guest {
        memory: (2, Some(2)),
        ..guest(b"C 2 Toy words\n")
    };
    let file = vec![0; MAX_DECODER_CONFIG_BYTES];
    assert_eq!(configure(&roomy, &file), Ok(Ok(setup(2, b""))));
    assert_eq!(
        configure(&roomy, &[&file[..], &[0]].concat()),
        Err(Rejection::InputSize)
    );
    let trapping = Guest {
        configure: Some(vec![0x00]),
        ..guest(b"")
    };
    assert_eq!(configure(&trapping, b""), Err(Rejection::Trap));
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    let endless = Guest {
        configure: Some(spin),
        ..guest(b"")
    };
    assert_eq!(configure(&endless, b""), Err(Rejection::Fuel));
}

/// `hiewbie_decode` that answers with `reply` when it gets the state `s?` and
/// the record 3, and with nothing otherwise.
fn checking(reply: &[u8]) -> Guest {
    let body = [
        // The state has two bytes and starts with an s.
        vec![0x20, 7],
        i32_const(2),
        vec![0x46],
        i32_const(INPUT),
        vec![0x2d, 0, 0],
        i32_const(i32::from(b's')),
        vec![0x46, 0x71],
        // The first record is 3, and no bytes before it are given.
        vec![0x20, 8, 0x42, 3, 0x51, 0x71],
        vec![0x20, 5, 0x45, 0x71],
        vec![0x04, 0x7f],
        i32_const(reply.len() as i32),
        vec![0x05],
        i32_const(0),
        vec![0x0b],
    ]
    .concat();
    Guest {
        decode: Some(body),
        ..guest(reply)
    }
}

fn decode(
    guest: &Guest,
    records: Option<RecordWindow<'_>>,
    bytes: &[u8],
) -> Result<Vec<ContributedInstruction>, Rejection> {
    let plugin = guest.load()?;
    let mut architecture = plugin.architectures()[0].clone();
    architecture.longest = 2;
    plugin.decode(
        &DecodeRequest {
            architecture: &architecture,
            profile: None,
            address: VirtualAddress::new(0x106),
            before: &[],
            bytes,
            endian: Endian::Little,
            count: 2,
            records,
        },
        still,
    )
}

#[test]
fn a_batch_has_the_state_and_the_number_of_its_first_record() {
    let window = RecordWindow {
        state: b"s1",
        first: 3,
    };
    let reply = b"I 2 ok A\nI 2 ok B\n";
    let rows = decode(&checking(reply), Some(window), &[1, 2, 3, 4]).unwrap();
    assert_eq!(
        rows.iter().map(|row| &row.text[..]).collect::<Vec<_>>(),
        ["A", "B"]
    );
    // Another state and another record reach the module as they are.
    for (state, first) in [(&b"t1"[..], 3), (b"s", 3), (b"s1", 4)] {
        let window = RecordWindow { state, first };
        assert!(decode(&checking(reply), Some(window), &[1, 2, 3, 4]).is_err());
    }
    // Every record has its size, and only the end of the bytes cuts one.
    for (reply, bytes) in [
        (&b"I 1 ok A\nI 2 ok B\n"[..], &[1, 2, 3, 4][..]),
        (b"I 2 ok A\nI 1 truncated\n", &[1, 2, 3, 4]),
        (b"I 2 ok A\nI 1 ok B\n", &[1, 2, 3]),
    ] {
        let rejected = decode(&checking(reply), Some(window), bytes);
        assert!(
            matches!(rejected, Err(Rejection::Decoded(_))),
            "{}: {rejected:?}",
            reply.escape_ascii()
        );
    }
    let rows = decode(
        &checking(b"I 2 ok A\nI 1 truncated\n"),
        Some(window),
        &[1, 2, 3],
    )
    .unwrap();
    assert_eq!(rows[1].length, 1);
}

#[test]
fn a_config_line_and_its_exports_belong_together() {
    let reply = b"C 2 Toy words\n";
    let problem = |guest: Guest| match guest.load().map(|_| ()) {
        Err(Rejection::Manifest(problem)) => problem,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        problem(Guest {
            configure: None,
            ..guest(reply)
        }),
        "a config= line needs a module that exports hiewbie_configure"
    );
    assert_eq!(
        problem(Guest {
            decode_records: false,
            ..guest(reply)
        }),
        "hiewbie_decode with a config= line takes (i32, i64, i32, i32, i32, i32, i32, i32, i64) and returns i32"
    );
    // The command of the module does not read the other argument.
    let mut second = guest(reply);
    second.manifest_arguments.push(Argument {
        id: "note".into(),
        kind: ArgumentKind::Text,
        ..second.manifest_arguments[0].clone()
    });
    assert_eq!(
        problem(second),
        "an argument= line needs a module that imports hiewbie.argument"
    );
    let mut plain = contributions();
    plain.decoders[0].config = None;
    assert_eq!(
        problem(Guest {
            manifest_contributions: plain,
            manifest_arguments: Vec::new(),
            decode_records: false,
            ..guest(reply)
        }),
        "hiewbie_configure needs a config= line"
    );
}

#[test]
fn the_core_gets_a_failed_configure_call_as_text() {
    let decoders = |guest: Guest| {
        let plugin = Arc::new(guest.load().unwrap());
        PluginDecoders::new([plugin], still).unwrap()
    };
    let answer = |guest: Guest| {
        let decoders = decoders(guest);
        let architecture = decoders.architectures()[0].clone();
        decoders.configure(&architecture, b"file")
    };
    assert_eq!(answer(guest(b"C 2 Toy words\n")), Ok(setup(2, b"")));
    assert_eq!(answer(guest(b"E not a table\n")), Err("not a table".into()));
    let trap = Guest {
        configure: Some(vec![0x00]),
        ..guest(b"")
    };
    assert_eq!(answer(trap), Err(Rejection::Trap.to_string()));
}
