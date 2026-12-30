//! The assembler point: load checks, reply records and the limits of a call.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hiewbie_core::extensions::{
    Contribution, ContributionPoint, Contributions, DecoderDeclaration, DecoderProfile,
};
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{AssembleRequest, AssemblyReply, Decoders};

use super::*;

/// One 16-bit decoder with a profile, and an assembler.
fn contributions() -> Contributions {
    Contributions {
        points: vec![
            Contribution {
                point: ContributionPoint::Decoder,
                version: 1,
            },
            Contribution {
                point: ContributionPoint::Assembler,
                version: 1,
            },
        ],
        decoders: vec![DecoderDeclaration {
            elf_code: None,
            id: "isa".into(),
            name: "Toy".into(),
            longest: 4,
            alignment: 2,
            address_bits: 16,
            profiles: vec![DecoderProfile {
                id: "small".into(),
                name: "Small".into(),
            }],
            machines: Vec::new(),
            odd: Vec::new(),
            bundle: None,
            context: None,
            config: None,
            unit: 1,
            pointer_unit: 1,
        }],
        address_space: None,
    }
}

/// An ABI 2 decoder and assembler whose `hiewbie_assemble` runs `body`. Its
/// decoder replies with one `nop`.
fn assembling(body: Vec<u8>) -> Guest {
    const DECODED: &[u8] = b"I 2 ok nop\n";
    Guest {
        abi: INTEGRATED_ABI,
        data: DECODED.to_vec(),
        decode: Some(i32_const(DECODED.len() as i32)),
        assemble: Some(body),
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    }
}

/// An assembler that always replies with `reply`.
fn replying(reply: &[u8]) -> Guest {
    Guest {
        data: reply.to_vec(),
        ..assembling(i32_const(reply.len() as i32))
    }
}

fn still() -> Duration {
    Duration::ZERO
}

fn assemble_with(
    plugin: &Plugin,
    source: &str,
    profile: Option<usize>,
    clock: fn() -> Duration,
) -> Result<AssemblyReply, Rejection> {
    let architecture = plugin.architectures()[0].clone();
    plugin.assemble(
        &AssembleRequest {
            architecture: &architecture,
            profile,
            address: VirtualAddress::new(0x200),
            endian: Endian::Little,
            source,
            destination: None,
        },
        clock,
    )
}

fn assemble(guest: &Guest) -> Result<AssemblyReply, Rejection> {
    assemble_with(&guest.load()?, "nop", None, still)
}

#[test]
fn an_assembler_reply_has_encodings_or_a_reason() {
    let plugin = replying(b"B 0C943400\nB 0a1F\n").load().unwrap();
    // Every call has a fresh instance.
    for _ in 0..2 {
        assert_eq!(
            assemble_with(&plugin, "jmp 68", Some(0), still),
            Ok(AssemblyReply::Candidates(vec![
                vec![0x0c, 0x94, 0x34, 0],
                vec![0x0a, 0x1f],
            ]))
        );
    }
    let longest = "AB".repeat(15);
    assert_eq!(
        assemble(&replying(format!("B {longest}\n").as_bytes())),
        Ok(AssemblyReply::Candidates(vec![vec![0xab; 15]]))
    );
    let eight = "B 0000\n".repeat(8);
    assert!(matches!(
        assemble(&replying(eight.as_bytes())),
        Ok(AssemblyReply::Candidates(candidates)) if candidates.len() == 8
    ));
    for reason in ["Illegal instruction: xyz", &"r".repeat(200)] {
        assert_eq!(
            assemble(&replying(format!("E {reason}\n").as_bytes())),
            Ok(AssemblyReply::Refused(reason.to_owned()))
        );
    }
    for (reply, number) in [("N 1c\n", 0x1c), ("N -2\n", -2), ("N 0\n", 0)] {
        assert_eq!(
            assemble(&replying(reply.as_bytes())),
            Ok(AssemblyReply::Number(number))
        );
    }
}

#[test]
fn every_wrong_form_of_an_assembler_reply_is_rejected() {
    let nine = "B 0000\n".repeat(9);
    let long = format!("B {}\n", "00".repeat(16));
    let reason = format!("E {}\n", "r".repeat(201));
    let form = "each with a line feed";
    let hex = "2 to 30 hexadecimal digits";
    let refusal = "1 to 200 printable ASCII";
    let number = "1 to 16 hexadecimal digits";
    for (reply, expected) in [
        (&b""[..], form),
        (b"B 0000", form),
        (b"E no", form),
        (b"\n", form),
        (b"B 0000\n\n", form),
        (b"X 0000\n", form),
        (b"B 0000\nE no\n", form),
        (b"B0000\n", form),
        (b"E\n", form),
        (b"B \n", hex),
        (b"B 0\n", hex),
        (b"B 000\n", hex),
        (b"B 00 00\n", hex),
        (b"B 0x00\n", hex),
        (b"B +0\n", hex),
        (b"B 00\r\n", hex),
        (long.as_bytes(), hex),
        (nine.as_bytes(), "more than 8 candidates"),
        (b"E \n", refusal),
        (b"E no\nB 0000\n", refusal),
        (b"E no\nE more\n", refusal),
        (b"E \xc3\xa9\n", refusal),
        (b"E bell\x07\n", refusal),
        (reason.as_bytes(), refusal),
        (b"B \xff\n", "not UTF-8"),
        (b"N\n", form),
        (b"N 1", form),
        (b"N \n", number),
        (b"N 0x1\n", number),
        (b"N +1\n", number),
        (b"N --1\n", number),
        (b"N 11112222333344445\n", number),
        (b"N ffffffffffffffff\n", number),
        (b"N 1\nN 2\n", number),
    ] {
        let rejection = assemble(&replying(reply)).unwrap_err();
        assert!(
            matches!(rejection, Rejection::Assembled(problem) if problem.contains(expected)),
            "{reply:?}: {rejection}"
        );
        assert!(
            rejection
                .to_string()
                .starts_with("invalid assembler reply: ")
        );
    }
    let huge = assembling(i32_const(MAX_OUTPUT_BYTES as i32 + 1));
    assert!(matches!(assemble(&huge), Err(Rejection::Output(_))));
    assert!(matches!(
        assemble(&assembling(i32_const(-1))),
        Err(Rejection::Output(_))
    ));
}

#[test]
fn an_assembler_that_traps_runs_too_long_or_calls_the_host_fails() {
    assert_eq!(assemble(&assembling(vec![0x00])), Err(Rejection::Trap));
    // An endless loop spends the budget of a decoder call.
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    assert_eq!(assemble(&assembling(spin.clone())), Err(Rejection::Fuel));
    static NOW: AtomicU64 = AtomicU64::new(0);
    fn jumping() -> Duration {
        Duration::from_secs(NOW.fetch_add(6, Ordering::Relaxed))
    }
    let plugin = assembling(spin).load().unwrap();
    assert_eq!(
        assemble_with(&plugin, "nop", None, jumping),
        Err(Rejection::Deadline(MAX_RUN_TIME))
    );
    let mut body = [i32_const(INPUT), i32_const(1), vec![0x10, 0]].concat();
    body.extend(i32_const(0));
    let guest = Guest {
        imports: vec![("hiewbie", "progress", 6)],
        manifest_long: true,
        ..assembling(body)
    };
    assert_eq!(
        assemble(&guest),
        Err(Rejection::Manifest("an assembler cannot call the host"))
    );
}

#[test]
fn the_host_checks_the_source_before_it_starts_the_guest() {
    let plugin = replying(b"B 0000\n").load().unwrap();
    for (source, profile) in [
        ("", None),
        (&"x".repeat(257)[..], None),
        ("nop\n", None),
        ("né", None),
        ("nop", Some(1)),
    ] {
        assert_eq!(
            assemble_with(&plugin, source, profile, still),
            Err(Rejection::InputSize),
            "{source:?}"
        );
    }
    assert!(assemble_with(&plugin, &"x".repeat(256), None, still).is_ok());
    // A decoder without the point has no assembler.
    let mut plain = contributions();
    plain.points.truncate(1);
    let plugin = Guest {
        assemble: None,
        manifest_contributions: plain,
        ..replying(b"")
    }
    .load()
    .unwrap();
    assert_eq!(
        assemble_with(&plugin, "nop", None, still),
        Err(Rejection::Manifest("the plugin declares no assembler"))
    );
}

#[test]
fn assembler_exports_and_declarations_match_both_ways() {
    let missing = Guest {
        assemble: None,
        ..replying(b"B 0000\n")
    };
    assert_eq!(
        missing.load().err(),
        Some(Rejection::Manifest(
            "a contributes=assembler@1 line needs a module that exports hiewbie_assemble"
        ))
    );
    let mut plain = contributions();
    plain.points.truncate(1);
    let undeclared = Guest {
        manifest_contributions: plain,
        ..replying(b"B 0000\n")
    };
    assert_eq!(
        undeclared.load().err(),
        Some(Rejection::Manifest(
            "hiewbie_assemble needs a contributes=assembler@1 line"
        ))
    );
    // Point the export at the function of `hiewbie_input`.
    let mut module = replying(b"B 0000\n").encode();
    let export = b"\x10hiewbie_assemble\x00";
    let at = module
        .windows(export.len())
        .position(|window| window == export)
        .unwrap();
    module[at + export.len()] = 1;
    let manifest = AnalysisManifest {
        contributions: contributions(),
        ..manifest(Input::Window, false)
    };
    assert_eq!(
        Plugin::load_validated(&module, &manifest).err(),
        Some(Rejection::Manifest(
            "hiewbie_assemble takes (i32, i64, i32, i32, i32, i64) and returns i32"
        ))
    );
    // A contribution needs ABI 2.
    let old = Guest {
        abi: ABI,
        ..replying(b"B 0000\n")
    };
    assert_eq!(
        old.load().err(),
        Some(Rejection::Manifest(
            "contribution points require plugin ABI 2"
        ))
    );
}

#[test]
fn plugin_decoders_offer_the_assembler_of_their_plugin() {
    let decoders =
        |guest: Guest| PluginDecoders::new([Arc::new(guest.load().unwrap())], still).unwrap();
    let good = decoders(replying(b"B 0000\n"));
    let architecture = good.architectures()[0].clone();
    assert!(good.assembles(&architecture));
    let request = AssembleRequest {
        architecture: &architecture,
        profile: None,
        address: VirtualAddress::new(0),
        endian: Endian::Big,
        source: "nop",
        destination: None,
    };
    assert_eq!(
        good.assemble(&request),
        Ok(AssemblyReply::Candidates(vec![vec![0, 0]]))
    );
    let failing = decoders(assembling(vec![0x00]));
    assert_eq!(failing.assemble(&request), Err("module trapped".to_owned()));
    let mut other = architecture.clone();
    other.name =
        hiewbie_core::instructions::ContributedName::parse_architecture("other.isa").unwrap();
    assert!(!good.assembles(&other));
}

#[test]
fn a_fault_of_the_assembler_leaves_the_decoder_of_the_editor() {
    use hiewbie_core::{Document, Editor, MemorySource, ViewMode};

    let plugin = Arc::new(assembling(vec![0x00]).load().unwrap());
    let decoders = PluginDecoders::new([plugin], still).unwrap();
    let architecture = decoders.architectures()[0].clone();
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 4])), false);
    editor.set_decoders(Some(Arc::new(decoders)));
    editor
        .dispatch(Command::SetDecodeMode(Some(
            hiewbie_core::instructions::DecodeMode::Contributed(architecture.name),
        )))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let error = editor.assemble_at_cursor("nop").unwrap_err();
    assert_eq!(
        error.to_string(),
        "The assembler of follow failed: module trapped"
    );
    let error = editor.assemble_at_cursor("nop").unwrap_err();
    assert_eq!(
        error.to_string(),
        "The assembler of follow stopped for this document: module trapped"
    );
    assert_eq!(editor.contributed_problem(architecture.name), None);
}
