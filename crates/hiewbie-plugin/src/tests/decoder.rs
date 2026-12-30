//! The decoder point: load checks, reply records and the batch budget.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::decoder::monotonic;
use hiewbie_core::extensions::{
    Contribution, ContributionPoint, Contributions, DecoderDeclaration, DecoderProfile,
};
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    ContributedStatus, DecodeRequest, Decoders, MAX_BATCH_INSTRUCTIONS, OperandRole, OperandSpan,
    StaticTarget, TargetKind,
};

use super::*;

/// One 12-bit decoder with two-byte instructions and one profile.
fn contributions() -> Contributions {
    Contributions {
        points: vec![Contribution {
            point: ContributionPoint::Decoder,
            version: 1,
        }],
        decoders: vec![DecoderDeclaration {
            elf_code: None,
            id: "chip8".into(),
            name: "CHIP-8".into(),
            longest: 2,
            alignment: 2,
            address_bits: 12,
            profiles: vec![DecoderProfile {
                id: "vip".into(),
                name: "COSMAC VIP".into(),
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

/// An ABI 2 decoder whose `hiewbie_decode` runs `body`.
fn decoding(body: Vec<u8>) -> Guest {
    Guest {
        abi: INTEGRATED_ABI,
        decode: Some(body),
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    }
}

/// A decoder that always replies with `reply`.
fn replying(reply: &str) -> Guest {
    Guest {
        data: reply.as_bytes().to_vec(),
        ..decoding(i32_const(reply.len() as i32))
    }
}

fn still() -> Duration {
    Duration::ZERO
}

const WINDOW: [u8; 4] = [0x12, 0x28, 0x00, 0xe0];

fn decode_with(
    plugin: &Plugin,
    bytes: &[u8],
    count: usize,
    profile: Option<usize>,
    clock: fn() -> Duration,
) -> Result<Vec<ContributedInstruction>, Rejection> {
    let architecture = plugin.architectures()[0].clone();
    plugin.decode(
        &DecodeRequest {
            architecture: &architecture,
            profile,
            address: VirtualAddress::new(0x200),
            before: &[],
            bytes,
            endian: Endian::Little,
            count,
            records: None,
        },
        clock,
    )
}

fn decode(guest: &Guest) -> Result<Vec<ContributedInstruction>, Rejection> {
    decode_with(&guest.load()?, &WINDOW, 2, None, still)
}

#[test]
fn a_decoder_reply_becomes_checked_instructions() {
    let plugin =
        replying("I 2 ok JP 228\nO 0 2 mnemonic\nO 3 6 address\nT jump 552\nI 2 unknown\n")
            .load()
            .unwrap();
    assert_eq!(plugin.architectures()[0].name.as_str(), "follow.chip8");
    assert_eq!(
        plugin.architectures()[0].profiles[0].name.as_str(),
        "follow.chip8.vip"
    );
    let decoded = decode_with(&plugin, &WINDOW, 2, Some(0), still).unwrap();
    assert_eq!(
        decoded,
        [
            ContributedInstruction {
                length: 2,
                status: ContributedStatus::Decoded,
                text: "JP 228".into(),
                delay_slot: None,
                operands: vec![
                    OperandSpan {
                        start: 0,
                        end: 2,
                        role: OperandRole::Mnemonic,
                    },
                    OperandSpan {
                        start: 3,
                        end: 6,
                        role: OperandRole::Address,
                    },
                ],
                targets: vec![StaticTarget {
                    kind: TargetKind::Jump,
                    address: VirtualAddress::new(0x228),
                    odd: false,
                }],
            },
            ContributedInstruction {
                length: 2,
                status: ContributedStatus::Unknown,
                text: String::new(),
                delay_slot: None,
                operands: Vec::new(),
                targets: Vec::new(),
            },
        ]
    );
    // The same module decodes again in a fresh instance, without a newline
    // at the end of its reply.
    let plugin = replying("I 2 ok CLS").load().unwrap();
    for _ in 0..2 {
        assert_eq!(
            decode_with(&plugin, &WINDOW[2..], 1, None, still).unwrap()[0].text,
            "CLS"
        );
    }
    // A decoder may also be an ordinary plugin with integrated commands, or
    // have neither commands nor views.
    assert_eq!(plugin.abi_contract.check(INTEGRATED_ABI), Ok(()));
}

#[test]
fn every_rule_of_a_decoder_reply_has_its_own_rejection() {
    let nine_targets = format!("I 2 ok JP 228\n{}", "T jump 552\n".repeat(9));
    let seventeen_spans = format!(
        "I 2 ok {}\n{}",
        "x".repeat(40),
        (0..17)
            .map(|index| format!("O {} {} register\n", index * 2, index * 2 + 1))
            .collect::<String>()
    );
    let cases: [(&str, &str); 22] = [
        (
            "I 0 ok X\n",
            "length is 0 or more than the declared longest",
        ),
        (
            "I 3 ok X\n",
            "length is 0 or more than the declared longest",
        ),
        (
            "I 2 ok A\nI 2 ok B\nI 2 ok C\n",
            "more instructions than the host asked for",
        ),
        (
            "I 2 ok A\nI 1 ok B\nI 2 ok C\n",
            "more instructions than the host asked for",
        ),
        ("I 2 ok A\nI 2 ok B\n\n", "not I, O or T"),
        ("", "not I, O or T"),
        ("I 02 ok X\n", "not decimal"),
        ("I -2 ok X\n", "not decimal"),
        (
            "I 2 fine X\n",
            "not ok, undefined, unknown, truncated or data",
        ),
        ("I 2 ok\n", "a decoded instruction needs text"),
        ("I 2 ok  X\n", "must not start or end with a space"),
        (
            "O 0 1 register\nI 2 ok X\n",
            "an O record comes before any I record",
        ),
        ("T jump 1\n", "a T record comes before any I record"),
        (
            "I 2 ok LD V1, 2\nO 3 9 register\n",
            "operand spans must lie inside the text",
        ),
        (
            "I 2 ok LD V1, 2\nO 3 5 colour\n",
            "not mnemonic, register, immediate or address",
        ),
        (
            "I 2 ok LD V1, 2\nO 3 5\n",
            "expected O <start> <end> <role>",
        ),
        (
            "I 2 ok JP 1000\nT jump 4096\n",
            "does not fit the declared address bits",
        ),
        (
            "I 2 ok JP 228\nT goto 552\n",
            "not jump, branch, call, read, write or vector",
        ),
        (
            "I 2 ok JP 228\nT jump 0x228\n",
            "a target address is not decimal",
        ),
        (
            "I 2 ok JP 228\nT jump 18446744073709551616\n",
            "a target address is not decimal",
        ),
        (&nine_targets, "more than 8 targets"),
        (&seventeen_spans, "more than 16 operand spans"),
    ];
    for (reply, expected) in cases {
        let rejection = decode(&replying(reply)).unwrap_err();
        assert!(
            matches!(rejection, Rejection::Decoded(problem) if problem.contains(expected)),
            "{reply:?}: {rejection}"
        );
        assert!(rejection.to_string().starts_with("invalid decoder reply: "));
    }
    for reply in [
        format!("I 2 ok {}\n", "x".repeat(81)),
        "I 2 ok bad\u{7}\n".into(),
        "I 2 ok \u{202e}JP\n".into(),
    ] {
        assert_eq!(
            decode(&replying(&reply)),
            Err(Rejection::Decoded(
                "instruction text must be at most 80 printable characters"
            )),
            "{reply:?}"
        );
    }
    // Eighty characters of any script fit.
    let longest = format!("I 2 ok {}\n", "β".repeat(80));
    assert!(decode(&replying(&longest)).is_ok());
    let mut invalid = b"I 2 ok ".to_vec();
    invalid.push(0xff);
    let guest = Guest {
        data: invalid.clone(),
        ..decoding(i32_const(invalid.len() as i32))
    };
    assert_eq!(
        decode(&guest),
        Err(Rejection::Decoded("the reply is not UTF-8"))
    );
    // Lengths past the window: the batch has three bytes.
    let plugin = replying("I 2 ok A\nI 2 ok B\n").load().unwrap();
    assert_eq!(
        decode_with(&plugin, &WINDOW[..3], 2, None, still),
        Err(Rejection::Decoded(
            "an instruction extends past the bytes the host gave"
        ))
    );
    // A reply over 256 KiB is not read.
    let guest = decoding(i32_const(MAX_OUTPUT_BYTES as i32 + 1));
    assert_eq!(decode(&guest), Err(Rejection::Output(REPORT_LENGTH)));
}

#[test]
fn a_batch_waits_for_a_busy_computer() {
    let plugin = replying("I 2 ok A\nI 2 ok B\n").load().unwrap();
    let expected = decode_with(&plugin, &WINDOW, 2, None, still);
    assert_eq!(expected.as_ref().map(Vec::len), Ok(2));
    set_wait(LONG_WAIT);
    assert_eq!(decode_with(&plugin, &WINDOW, 2, None, slow_clock), expected);
    set_wait(MAX_RUN_TIME);
    assert_eq!(
        decode_with(&plugin, &WINDOW, 2, None, slow_clock),
        Err(Rejection::Deadline(MAX_RUN_TIME))
    );
}

#[test]
fn a_decoder_that_traps_or_runs_too_long_fails_its_batch() {
    assert_eq!(decode(&decoding(vec![0x00])), Err(Rejection::Trap));
    // An endless loop spends the decoder budget, a tenth of an analysis.
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    assert_eq!(decode(&decoding(spin.clone())), Err(Rejection::Fuel));
    // The deadline counts from before instantiation, by the caller's clock.
    static NOW: AtomicU64 = AtomicU64::new(0);
    fn jumping() -> Duration {
        Duration::from_secs(NOW.fetch_add(6, Ordering::Relaxed))
    }
    let plugin = decoding(spin).load().unwrap();
    let rejection = decode_with(&plugin, &WINDOW, 2, None, jumping).unwrap_err();
    assert_eq!(rejection, Rejection::Deadline(MAX_RUN_TIME));
    assert_eq!(
        rejection.to_string(),
        "module exceeded its 10-second time limit"
    );
    // A decoder sees only its batch: a host call stops it.
    let mut body = [i32_const(INPUT), i32_const(1), vec![0x10, 0]].concat();
    body.extend(i32_const(0));
    let guest = Guest {
        imports: vec![("hiewbie", "progress", 6)],
        manifest_long: true,
        ..decoding(body)
    };
    assert_eq!(
        decode(&guest),
        Err(Rejection::Manifest("a decoder cannot call the host"))
    );
}

#[test]
fn the_host_checks_a_batch_before_it_starts_the_guest() {
    let plugin = replying("I 2 ok CLS\n").load().unwrap();
    for (bytes, count, profile) in [
        (&[][..], 1, None),
        (&WINDOW[..], 0, None),
        (&WINDOW[..], MAX_BATCH_INSTRUCTIONS + 1, None),
        (&WINDOW[..], 1, Some(1)),
        (&[0; MAX_DECODE_WINDOW + 1][..], 1, None),
    ] {
        assert_eq!(
            decode_with(&plugin, bytes, count, profile, still),
            Err(Rejection::InputSize)
        );
    }
    let mut other = plugin.architectures()[0].clone();
    other.name =
        hiewbie_core::instructions::ContributedName::parse_architecture("other.chip8").unwrap();
    let request = DecodeRequest {
        architecture: &other,
        profile: None,
        address: VirtualAddress::new(0),
        before: &[],
        bytes: &WINDOW,
        endian: Endian::Little,
        count: 1,
        records: None,
    };
    assert_eq!(
        plugin.decode(&request, still),
        Err(Rejection::Manifest(
            "the plugin does not declare this decoder"
        ))
    );
}

#[test]
fn decoder_exports_and_declarations_match_both_ways() {
    // Declared without the export.
    let missing = Guest {
        abi: INTEGRATED_ABI,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    };
    assert_eq!(
        missing.load().err(),
        Some(Rejection::Manifest(
            "a decoder= line needs a module that exports hiewbie_decode"
        ))
    );
    // Exported without the declaration.
    let undeclared = Guest {
        manifest_contributions: Contributions::default(),
        ..replying("I 2 ok CLS\n")
    };
    assert_eq!(
        undeclared.load().err(),
        Some(Rejection::Manifest(
            "hiewbie_decode needs contributes=decoder@1 or decoder@2 and a decoder= line"
        ))
    );
    // A contribution needs ABI 2.
    let old = Guest {
        abi: ABI,
        ..replying("I 2 ok CLS\n")
    };
    assert_eq!(
        old.load().err(),
        Some(Rejection::Manifest(
            "contribution points require plugin ABI 2"
        ))
    );
    // A decoder needs the input buffer even when its analysis reads the
    // document itself.
    let document = Guest {
        imports: READS.to_vec(),
        manifest_input: Input::Document,
        ..replying("I 2 ok CLS\n")
    };
    let plugin = document.load().unwrap();
    assert_eq!(
        decode_with(&plugin, &WINDOW, 1, None, still).unwrap().len(),
        1
    );
}

#[test]
fn a_decoder_export_has_the_declared_signature() {
    // `hiewbie_decode` exported with the type of `hiewbie_input`.
    let mut module = replying("I 2 ok CLS\n").encode();
    let export = b"\x0ehiewbie_decode\x00";
    let at = module
        .windows(export.len())
        .position(|window| window == export)
        .unwrap();
    // Point the export at the function of `hiewbie_input` instead.
    module[at + export.len()] = 1;
    let manifest = AnalysisManifest {
        contributions: contributions(),
        ..manifest(Input::Window, false)
    };
    assert_eq!(
        Plugin::load_validated(&module, &manifest).err(),
        Some(Rejection::Manifest(
            "hiewbie_decode takes (i32, i64, i32, i32, i32) and returns i32"
        ))
    );
}

#[test]
fn plugin_decoders_serve_the_core_and_report_failures_as_text() {
    let good = Arc::new(replying("I 2 ok CLS\n").load().unwrap());
    let plain = Arc::new(Guest::report("M nothing\n").load().unwrap());
    assert!(PluginDecoders::new([plain.clone()], still).is_none());
    let decoders = PluginDecoders::new([plain, good], still).unwrap();
    let architecture = decoders.architectures()[0].clone();
    assert_eq!(architecture.name.as_str(), "follow.chip8");
    let request = DecodeRequest {
        architecture: &architecture,
        profile: None,
        address: VirtualAddress::new(0x200),
        before: &[],
        bytes: &WINDOW[2..],
        endian: Endian::Little,
        count: 1,
        records: None,
    };
    assert_eq!(decoders.decode(&request).unwrap()[0].text, "CLS");
    let failing = Arc::new(decoding(vec![0x00]).load().unwrap());
    let decoders = PluginDecoders::new([failing], still).unwrap();
    assert_eq!(
        decoders.decode(&request).unwrap_err(),
        "module trapped".to_owned()
    );
}

#[test]
fn instruction_descriptions_reject_control_invalid_and_oversized_text() {
    use crate::decoder::read_description;
    use hiewbie_core::instructions::MAX_INSTRUCTION_DESCRIPTION_BYTES;

    for rejected in [
        Vec::new(),
        b" ".to_vec(),
        b"two\nlines".to_vec(),
        b"escape\x1b".to_vec(),
        vec![0xff],
        vec![b'x'; MAX_INSTRUCTION_DESCRIPTION_BYTES + 1],
    ] {
        assert_eq!(read_description(rejected), None);
    }
    assert_eq!(
        read_description(b"Moves the byte.".to_vec()).as_deref(),
        Some("Moves the byte.")
    );
}

#[test]
fn the_shipped_chip8_decoder_decodes_through_the_runtime() {
    use hiewbie_core::extensions::Artifact;

    let bytes = include_bytes!("../../../../examples/plugins/chip8-decoder/chip8-decoder.hxe");
    let Descriptor::Analysis(manifest) = Artifact::parse(bytes).unwrap().descriptor else {
        panic!("expected a plugin");
    };
    let plugin = Arc::new(Plugin::load(bytes, &manifest).unwrap());
    let decoders = PluginDecoders::new([plugin], monotonic).unwrap();
    let architecture = decoders.architectures()[0].clone();
    assert_eq!(architecture.name.as_str(), "chip8-decoder.chip8");
    assert_eq!(
        (
            architecture.longest,
            architecture.alignment,
            architecture.address_bits
        ),
        (2, 2, 12)
    );
    // CLS, LD I 20C, JP 20A, SE VA 05 at FFCh would skip past FFFh, SCD 4.
    let program = [0x00, 0xe0, 0xa2, 0x0c, 0x12, 0x0a, 0x00, 0xc4, 0x12];
    let request = |profile, address| DecodeRequest {
        architecture: &architecture,
        profile,
        address: VirtualAddress::new(address),
        before: &[],
        bytes: &program,
        endian: Endian::Little,
        count: MAX_BATCH_INSTRUCTIONS,
        records: None,
    };
    let describe = DecodeRequest {
        bytes: &program[..2],
        count: 1,
        ..request(None, 0x200)
    };
    assert_eq!(
        decoders.describe(&describe).as_deref(),
        Some("Clears the display.")
    );
    let incomplete = DecodeRequest {
        bytes: &program[..1],
        ..describe
    };
    assert_eq!(decoders.describe(&incomplete), None);
    let decoded = decoders.decode(&request(None, 0x200)).unwrap();
    assert_eq!(
        decoded
            .iter()
            .map(|instruction| (
                instruction.length,
                instruction.status,
                instruction.text.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            (2, ContributedStatus::Decoded, "CLS"),
            (2, ContributedStatus::Decoded, "LD I, #20C"),
            (2, ContributedStatus::Decoded, "JP #20A"),
            (2, ContributedStatus::Decoded, "SYS #0C4"),
            (1, ContributedStatus::Truncated, ""),
        ]
    );
    assert_eq!(
        decoded[1].targets,
        [StaticTarget {
            kind: TargetKind::Read,
            address: VirtualAddress::new(0x20c),
            odd: false,
        }]
    );
    assert_eq!(decoded[2].targets[0].kind, TargetKind::Jump);
    // The SUPER-CHIP profile knows the scroll.
    let schip = architecture
        .profiles
        .iter()
        .position(|profile| profile.name.local() == "schip");
    assert_eq!(
        decoders.decode(&request(schip, 0x200)).unwrap()[3].text,
        "SCD #4"
    );
    // A skip whose target does not fit 12 bits has no target.
    let skip = [0x3a, 0x05];
    let near_end = DecodeRequest {
        bytes: &skip,
        ..request(None, 0xffc)
    };
    let decoded = decoders.decode(&near_end).unwrap();
    assert_eq!(decoded[0].text, "SE VA, #05");
    assert!(decoded[0].targets.is_empty());
}
