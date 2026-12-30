//! `decoder@2`: the header of a file selects the decoder of a loaded plugin
//! and its profile. The `toy-machine` test plugin decodes an instruction set
//! that no real file uses.

use std::sync::Arc;

use hiewbie_core::extensions::{
    Artifact, Contribution, ContributionPoint, Contributions, DecoderDeclaration, DecoderProfile,
};
use hiewbie_core::formats::Endian;
use hiewbie_core::instructions::{
    ContributedName, CpuProfile, DecodeMode, DecodeStatus, Decoders, DelaySlot, MachineBinding,
    MachineFacts, MachineFormat, ProfileChoice,
};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceListProgress, SearchProgress,
    ViewMode,
};

use super::*;

#[path = "../../../../tests/fixtures/toy_machine_images.rs"]
mod images;

use images::{CODE_OFFSET, CPU_TYPE, ELF_CODE, MACHINE, MACHO_CODE, PE_CODE, PE_CODE_OFFSET};

fn toy() -> Arc<Plugin> {
    let bytes = include_bytes!("../../../../tests/fixtures/plugins/toy-machine/toy-machine.hxe");
    let Descriptor::Analysis(manifest) = Artifact::parse(bytes).unwrap().descriptor else {
        panic!("expected a plugin");
    };
    Arc::new(Plugin::load(bytes, &manifest).unwrap())
}

/// Give the editor the decoders of `plugins`, with a clock that stands still:
/// a busy computer must not stop a healthy module. The fuel still limits it.
pub(super) fn load(editor: &mut Editor<MemorySource>, plugins: Vec<Arc<Plugin>>) {
    let decoders = PluginDecoders::new(plugins, || Duration::ZERO).unwrap();
    editor.set_decoders(Some(Arc::new(decoders)));
    editor.refresh_analysis();
}

pub(super) fn open(image: Vec<u8>, plugins: Vec<Arc<Plugin>>, code: u64) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
    if !plugins.is_empty() {
        load(&mut editor, plugins);
    }
    editor
        .dispatch(Command::Goto(FileOffset::new(code)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

pub(super) fn texts(editor: &mut Editor<MemorySource>, count: usize) -> Vec<(u64, String)> {
    editor
        .code_rows(count)
        .unwrap()
        .iter()
        .map(|row| {
            (
                row.instruction.address.get(),
                row.instruction.display_text().to_string(),
            )
        })
        .collect()
}

pub(super) fn profile(editor: &Editor<MemorySource>) -> Option<&str> {
    editor.machine_profile().map(|profile| profile.name.local())
}

/// The rows of the test program at `code`, big-endian or little-endian, with
/// the base or the extended profile.
fn program(code: u64, big: bool, extended: bool) -> Vec<(u64, String)> {
    let (first, second) = if big {
        ("1234", "0005")
    } else {
        ("3412", "0500")
    };
    let digits = |at: u64| format!("{:08X}", code + at);
    [
        (0x00, format!("LDI R1, #{first}")),
        (0x04, format!("JSR {}", digits(0x10))),
        (0x06, format!("LDI R2, #{second} ; delay slot")),
        (0x0a, format!("BRA {}", digits(0))),
        (0x0c, "NOP ; delay slot".into()),
        (
            0x0e,
            if extended {
                "MUL R3".into()
            } else {
                "#UNK".into()
            },
        ),
        (0x10, "LDV R4".into()),
        (0x20, "LDW R5".into()),
        (0x32, "RTS".into()),
        (0x34, "NOP ; delay slot".into()),
    ]
    .map(|(at, text)| (code + at, text))
    .into()
}

#[test]
fn a_header_selects_the_decoder_that_claims_its_machine() {
    for (image, offset, code, big, extended) in [
        (images::elf(MACHINE, 0), CODE_OFFSET, ELF_CODE, true, false),
        (images::pe(MACHINE), PE_CODE_OFFSET, PE_CODE, false, true),
        (
            images::macho(CPU_TYPE, 0),
            CODE_OFFSET,
            MACHO_CODE,
            false,
            false,
        ),
        (
            images::macho(CPU_TYPE, 2),
            CODE_OFFSET,
            MACHO_CODE,
            false,
            true,
        ),
    ] {
        let mut editor = open(image.clone(), vec![toy()], offset);
        let decoder = editor.machine_decoder().unwrap();
        assert_eq!(decoder.name.as_str(), "toy-machine.toy");
        let name = decoder.name;
        assert_eq!(texts(&mut editor, 10), program(code, big, extended));
        assert_eq!(
            editor.decode_context().mode,
            Some(DecodeMode::Contributed(name))
        );
        assert_eq!(editor.cpu_profile_override(), None);

        // Without the plugin the file shows its raw bytes.
        let mut plain = open(image, Vec::new(), offset);
        assert!(plain.machine_decoder().is_none());
        assert_eq!(plain.decode_context().mode, None);
        assert_eq!(
            plain.code_rows(4).unwrap_err().to_string(),
            "select an instruction architecture; no supported ISA was inferred"
        );
        // Loading the plugin afterwards decodes the open file, and removing
        // it brings the raw bytes back.
        load(&mut plain, vec![toy()]);
        assert_eq!(texts(&mut plain, 10), program(code, big, extended));
        plain.set_decoders(None);
        plain.refresh_analysis();
        assert_eq!(plain.decode_context().mode, None);
        assert!(plain.machine_decoder().is_none());
    }
    // Another machine value is not claimed.
    let editor = open(images::elf(60_001, 0), vec![toy()], CODE_OFFSET);
    assert!(editor.machine_decoder().is_none());
    assert_eq!(editor.decode_context().mode, None);
}

#[test]
fn the_plugin_chooses_the_profile_from_the_header_flags() {
    for (flags, expected, extended) in [
        (0, None, false),
        (1, Some("base"), false),
        (2, Some("extended"), true),
        (0x7000_0002, Some("extended"), true),
    ] {
        let mut editor = open(images::elf(MACHINE, flags), vec![toy()], CODE_OFFSET);
        assert_eq!(profile(&editor), expected, "{flags:X}");
        assert_eq!(
            texts(&mut editor, 10),
            program(ELF_CODE, true, extended),
            "{flags:X}"
        );
    }
    // The PE line names the profile, and the module keeps it.
    let editor = open(images::pe(MACHINE), vec![toy()], PE_CODE_OFFSET);
    assert_eq!(profile(&editor), Some("extended"));
    // A number without a cpu= line stops the plugin; the bytes stay.
    let mut editor = open(images::elf(MACHINE, 15), vec![toy()], CODE_OFFSET);
    let name = editor.machine_decoder().unwrap().name;
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Data);
    assert_eq!(
        editor.contributed_problem(name).unwrap(),
        "toy-machine stopped for this document: invalid decoder reply: hiewbie_profile returned neither -2, -1 nor the index of a cpu= line"
    );
}

#[test]
fn an_override_wins_and_survives_a_reload_of_the_plugin() {
    let mut editor = open(images::elf(MACHINE, 2), vec![toy()], CODE_OFFSET);
    let architecture = editor.machine_decoder().unwrap().clone();
    let base = CpuProfile::Contributed(architecture.profiles[0].name);
    editor.dispatch(Command::SetCpuProfile(Some(base))).unwrap();
    editor
        .dispatch(Command::SetEndian(Some(Endian::Little)))
        .unwrap();
    assert_eq!(texts(&mut editor, 10), program(ELF_CODE, false, false));
    load(&mut editor, vec![toy()]);
    assert_eq!(editor.cpu_profile_override(), Some(base));
    assert_eq!(texts(&mut editor, 10), program(ELF_CODE, false, false));

    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    load(&mut editor, vec![toy()]);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_32));
    // Without overrides the header selects the decoder and profile again.
    editor.dispatch(Command::SetDecodeMode(None)).unwrap();
    editor.dispatch(Command::SetCpuProfile(None)).unwrap();
    editor.dispatch(Command::SetEndian(None)).unwrap();
    assert_eq!(texts(&mut editor, 10), program(ELF_CODE, true, true));
}

#[test]
fn long_instructions_step_down_and_back() {
    let mut editor = open(images::elf(MACHINE, 2), vec![toy()], CODE_OFFSET);
    let rows = editor.code_rows(10).unwrap();
    assert_eq!(rows[6].instruction.bytes().len(), 16);
    assert_eq!(rows[7].instruction.bytes().len(), 18);
    assert_eq!(
        rows[7].instruction.bytes(),
        &images::PROGRAM[0x20..0x32],
        "all bytes of the longest instruction"
    );
    let starts: Vec<u64> = rows.iter().map(|row| row.offset.get()).collect();
    for &start in &starts[1..] {
        editor.dispatch(Command::MoveCode(1)).unwrap();
        assert_eq!(editor.cursor().get(), start);
    }
    // A fresh view above the first row has no rendered rows to step through.
    editor
        .dispatch(Command::Goto(FileOffset::new(starts[9])))
        .unwrap();
    for &start in starts[..9].iter().rev() {
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor().get(), start);
    }
}

#[test]
fn a_delay_slot_is_known_without_the_branch_on_the_screen() {
    for slot in [0x06, 0x0c, 0x34] {
        let mut editor = open(images::elf(MACHINE, 0), vec![toy()], CODE_OFFSET + slot);
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(
            rows[0].instruction.delay_slot,
            Some(DelaySlot::Always),
            "{slot:X}"
        );
    }
    // The first instruction of the code has header bytes in front of it.
    let mut editor = open(images::elf(MACHINE, 0), vec![toy()], CODE_OFFSET);
    assert_eq!(editor.code_rows(1).unwrap()[0].instruction.delay_slot, None);
}

#[test]
fn bytes_that_are_not_an_instruction_have_a_mark() {
    // BRA, an invalid opcode in its slot, an unknown one and a part of LDI.
    let code = [2, 0, 0x3f, 0, 0x30, 0, 1, 2, 3];
    let mut image = images::elf(MACHINE, 0);
    image.truncate(CODE_OFFSET as usize);
    image.extend(code);
    let mut editor = open(image, vec![toy()], CODE_OFFSET);
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(
            ContributedName::parse_architecture("toy-machine.toy").unwrap(),
        ))))
        .unwrap();
    let rows = editor.code_rows(8).unwrap();
    let shown: Vec<_> = rows
        .iter()
        .skip(1)
        .map(|row| {
            let text = row.instruction.display_text();
            (row.instruction.length, text.into_owned())
        })
        .collect();
    let expected = [(2, "#UD ; delay slot"), (2, "#UNK"), (3, "#TRUNC")];
    assert_eq!(
        shown,
        expected.map(|(length, text)| (length, text.to_owned()))
    );
}

#[test]
fn a_branch_with_a_delay_slot_is_followed() {
    let mut editor = open(images::elf(MACHINE, 0), vec![toy()], CODE_OFFSET);
    let rows = editor.code_rows(10).unwrap();
    assert_eq!(rows[1].branch_number, Some(1));
    assert_eq!(rows[3].branch_number, Some(2));
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), CODE_OFFSET + 0x10);
    editor.dispatch(Command::ReturnBranch).unwrap();
    let _ = editor.code_rows(10).unwrap();
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!(editor.cursor().get(), CODE_OFFSET);
}

/// Run F6 to its result.
fn search(editor: &mut Editor<MemorySource>) -> Result<SearchProgress, String> {
    for _ in 0..10_000 {
        match editor
            .step_search(4096)
            .map_err(|error| error.to_string())?
        {
            Some(SearchProgress::Pending { .. }) => {}
            Some(progress) => return Ok(progress),
            None => panic!("no search is active"),
        }
    }
    panic!("the search does not end")
}

/// The hits of the complete reference list, as offset, kind and byte count.
pub(super) fn references(
    editor: &mut Editor<MemorySource>,
    budget: usize,
) -> Vec<(u64, String, usize)> {
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    let mut hits = Vec::new();
    loop {
        let progress = editor.step_reference_list(budget).unwrap();
        let list = editor.reference_list().unwrap();
        match progress {
            ReferenceListProgress::Scanning => continue,
            ReferenceListProgress::More | ReferenceListProgress::Complete => {
                hits.extend(list.hits().iter().map(|hit| {
                    let bytes = hit.bytes().len();
                    (hit.source.offset.get(), hit.kind.to_string(), bytes)
                }));
            }
            ReferenceListProgress::Incomplete => panic!("{:?}", list.incomplete_reason()),
        }
        if progress == ReferenceListProgress::Complete {
            return hits;
        }
        editor
            .dispatch(Command::ChangeReferencePage(false))
            .unwrap();
    }
}

/// [`images::PROGRAM`] with a read, a call and a branch that name +10.
fn referring() -> [u8; 54] {
    let mut program = images::PROGRAM;
    // LDA +10 instead of LDI R1; BRA +10 in the place of BRA +0.
    program[..4].copy_from_slice(&[0x05, 0x07, 0, 0]);
    program[0x0b] = 0x02;
    program
}

fn with_program(mut image: Vec<u8>, at: u64, program: &[u8]) -> Vec<u8> {
    image[at as usize..][..program.len()].copy_from_slice(program);
    image
}

#[test]
fn a_reference_search_decodes_with_the_extension() {
    let raw = |bytes: Vec<u8>| {
        let mut editor = open(bytes, vec![toy()], 0);
        let name = editor.contributed_architectures()[0].name;
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))))
            .unwrap();
        editor
    };
    for (mut editor, code, classes) in [
        (raw(referring().to_vec()), 0, "Branch, memory"),
        (
            open(
                with_program(images::elf(MACHINE, 0), CODE_OFFSET, &referring()),
                vec![toy()],
                CODE_OFFSET,
            ),
            CODE_OFFSET,
            "Branch, memory, relocation",
        ),
        (
            open(
                with_program(images::pe(MACHINE), PE_CODE_OFFSET, &referring()),
                vec![toy()],
                PE_CODE_OFFSET,
            ),
            PE_CODE_OFFSET,
            "Branch, memory, relocation",
        ),
        (
            open(
                with_program(images::macho(CPU_TYPE, 0), CODE_OFFSET, &referring()),
                vec![toy()],
                CODE_OFFSET,
            ),
            CODE_OFFSET,
            "Branch, memory, relocation",
        ),
    ] {
        let target = FileOffset::new(code + 0x10);
        editor.dispatch(Command::Goto(target)).unwrap();
        // F6 stops at each instruction, and repeating it continues.
        editor.dispatch(Command::FindReferences).unwrap();
        for at in [0x00, 0x04, 0x0a] {
            assert_eq!(
                search(&mut editor),
                Ok(SearchProgress::Found(FileOffset::new(code + at)))
            );
            assert_eq!(editor.cursor().get(), code + at);
            assert_eq!(editor.mode(), ViewMode::Code);
            editor.dispatch(Command::NextReference).unwrap();
        }
        assert_eq!(search(&mut editor), Ok(SearchProgress::NotFound));

        // The list has the same hits, whatever the size of a step.
        editor.dispatch(Command::Goto(target)).unwrap();
        for budget in [1, 7, 4096] {
            assert_eq!(
                references(&mut editor, budget),
                [
                    (code, "Memory".to_owned(), 2),
                    (code + 0x04, "Branch".to_owned(), 2),
                    (code + 0x0a, "Branch".to_owned(), 2),
                ]
            );
        }
        assert_eq!(editor.reference_list().unwrap().query().classes(), classes);
    }
}

#[test]
fn a_bytewise_reference_search_decodes_at_every_byte() {
    // At +1, inside NOP 05, LDA names +10; decoding by instructions skips it.
    let mut program = vec![0; 0x40];
    program[1..3].copy_from_slice(&[0x05, 0x06]);
    let mut editor = open(program, vec![toy()], 0x0f);
    let name = editor.contributed_architectures()[0].name;
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))))
        .unwrap();
    assert_eq!(references(&mut editor, 4096), []);
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    for budget in [1, 4096] {
        assert_eq!(
            references(&mut editor, budget),
            [(1, "Memory".to_owned(), 2)]
        );
    }
}

#[test]
fn a_reference_search_waits_for_a_busy_computer_and_stops_at_the_time_limit() {
    let open = || {
        let mut editor = open(referring().to_vec(), Vec::new(), 0);
        let decoders = PluginDecoders::new([toy()], slow_clock).unwrap();
        let name = decoders.architectures()[0].name;
        editor.set_decoders(Some(Arc::new(decoders)));
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))))
            .unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(0x10)))
            .unwrap();
        editor
    };
    let mut editor = open();
    let expected = references(&mut editor, 4096);
    assert_eq!(expected.len(), 3);

    let mut editor = open();
    set_wait(LONG_WAIT);
    assert_eq!(references(&mut editor, 4096), expected);

    // A call out of time: the list says why it is not complete.
    let mut editor = open();
    set_wait(MAX_RUN_TIME);
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    assert_eq!(
        editor.step_reference_list(4096).unwrap(),
        ReferenceListProgress::Incomplete
    );
    let list = editor.reference_list().unwrap();
    assert!(list.hits().is_empty());
    assert_eq!(
        list.incomplete_reason(),
        Some("toy-machine stopped for this document: module exceeded its 10-second time limit")
    );
}

#[test]
fn a_reply_longer_than_the_declared_maximum_stops_the_plugin() {
    let mut image = images::elf(MACHINE, 0);
    image[CODE_OFFSET as usize] = 0xee;
    let mut editor = open(image, vec![toy()], CODE_OFFSET);
    let name = editor.machine_decoder().unwrap().name;
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Data);
    assert_eq!(
        editor.contributed_problem(name).unwrap(),
        "toy-machine stopped for this document: invalid decoder reply: an instruction length is 0 or more than the declared longest instruction"
    );
}

/// One decoder of version 2 for the ELF machine of the test files.
fn contributions() -> Contributions {
    Contributions {
        points: vec![Contribution {
            point: ContributionPoint::Decoder,
            version: 2,
        }],
        decoders: vec![DecoderDeclaration {
            elf_code: None,
            id: "other".into(),
            name: "Other".into(),
            longest: 4,
            alignment: 2,
            address_bits: 32,
            profiles: vec![DecoderProfile {
                id: "one".into(),
                name: "One".into(),
            }],
            machines: vec![MachineBinding {
                format: MachineFormat::Elf,
                machine: MACHINE.into(),
                profile: None,
            }],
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

/// A `decoder@2` guest that always replies with `reply`.
fn replying(reply: &str) -> Guest {
    Guest {
        abi: INTEGRATED_ABI,
        data: reply.as_bytes().to_vec(),
        decode: Some(i32_const(reply.len() as i32)),
        decode_two: true,
        manifest_contributions: contributions(),
        ..Guest::returning(0)
    }
}

#[test]
fn the_first_loaded_plugin_that_claims_a_machine_decodes_it() {
    let other = Arc::new(replying("I 2 ok OTHER\n").load().unwrap());
    let mut editor = open(
        images::elf(MACHINE, 0),
        vec![toy(), Arc::clone(&other)],
        CODE_OFFSET,
    );
    assert_eq!(texts(&mut editor, 1)[0].1, "LDI R1, #1234");
    load(&mut editor, vec![other, toy()]);
    assert_eq!(
        editor.machine_decoder().unwrap().name.as_str(),
        "follow.other"
    );
    assert_eq!(texts(&mut editor, 1)[0].1, "OTHER");
}

fn request<'a>(
    architecture: &'a hiewbie_core::instructions::ContributedArchitecture,
    before: &'a [u8],
) -> DecodeRequest<'a> {
    DecodeRequest {
        architecture,
        profile: None,
        address: hiewbie_core::formats::VirtualAddress::new(0x100),
        before,
        bytes: &[0; 4],
        endian: Endian::Little,
        count: 2,
        records: None,
    }
}

#[test]
fn delay_slots_are_checked() {
    let decode = |guest: &Guest, before: &[u8]| {
        let plugin = guest.load().unwrap();
        let architecture = plugin.architectures()[0].clone();
        plugin.decode(&request(&architecture, before), || Duration::ZERO)
    };
    let slots = |reply: &str, before: &[u8]| {
        decode(&replying(reply), before)
            .unwrap()
            .iter()
            .map(|instruction| instruction.delay_slot)
            .collect::<Vec<_>>()
    };
    let (always, conditional) = (Some(DelaySlot::Always), Some(DelaySlot::Conditional));
    assert_eq!(
        slots("I 2 ok,slot A\nI 2 unknown,slot\n", &[1, 2]),
        [always, always]
    );
    assert_eq!(
        slots(
            "I 2 ok,conditional-slot A\nI 2 undefined,conditional-slot\n",
            &[1, 2]
        ),
        [conditional, conditional]
    );
    assert_eq!(slots("I 2 ok A\nI 2 ok,slot B\n", &[]), [None, always]);
    for (reply, before, problem) in [
        (
            "I 2 ok,slot A\n",
            &[][..],
            "a delay slot has no instruction before it",
        ),
        (
            "I 2 data,slot\n",
            &[1, 2][..],
            "only an ok, undefined or unknown instruction can be a delay slot",
        ),
        (
            "I 2 truncated,conditional-slot\n",
            &[1, 2][..],
            "only an ok, undefined or unknown instruction can be a delay slot",
        ),
        (
            "I 2 ok,delay A\n",
            &[1, 2][..],
            "an instruction status is not ok, undefined, unknown, truncated or data",
        ),
    ] {
        assert_eq!(
            decode(&replying(reply), before),
            Err(Rejection::Decoded(problem)),
            "{reply}"
        );
    }
    // More context than one longest instruction is a mistake of the host.
    assert_eq!(
        decode(&replying("I 2 ok A\n"), &[0; 5]),
        Err(Rejection::InputSize)
    );
    // Version 1 has no delay slots.
    let mut old = replying("I 2 ok,slot A\n");
    old.decode_two = false;
    old.manifest_contributions.points[0].version = 1;
    old.manifest_contributions.decoders[0].machines.clear();
    assert_eq!(
        decode(&old, &[]),
        Err(Rejection::Decoded(
            "an instruction status is not ok, undefined, unknown, truncated or data"
        ))
    );
}

#[test]
fn the_window_starts_with_the_context_and_the_call_names_the_byte_order() {
    // Returns the length of the reply "I 2 ok A" only when the arguments
    // `before` and `order`, locals 5 and 6, have the expected values.
    let guest = |expected: [i32; 2]| {
        let mut body = Vec::new();
        for (local, value) in [5, 6].into_iter().zip(expected) {
            body.extend([0x20, local]);
            body.extend(i32_const(value));
            body.extend([0x46]);
        }
        // and; i32.const 8; i32.mul
        body.push(0x71);
        body.extend(i32_const(8));
        body.push(0x6c);
        Guest {
            decode: Some(body),
            ..replying("I 2 ok A")
        }
    };
    for (before, endian, expected) in [
        (&[][..], Endian::Little, [0, 0]),
        (&[1, 2][..], Endian::Big, [2, 1]),
    ] {
        let plugin = guest(expected).load().unwrap();
        let architecture = plugin.architectures()[0].clone();
        let request = DecodeRequest {
            endian,
            ..request(&architecture, before)
        };
        assert_eq!(
            plugin.decode(&request, || Duration::ZERO).unwrap()[0].text,
            "A"
        );
        let request = DecodeRequest {
            endian: if endian == Endian::Big {
                Endian::Little
            } else {
                Endian::Big
            },
            ..request
        };
        assert!(plugin.decode(&request, || Duration::ZERO).is_err());
    }
    // A `context=` line gives more bytes than one longest instruction.
    let mut wide = guest([600, 0]);
    wide.manifest_contributions.decoders[0].context = Some(600);
    let plugin = wide.load().unwrap();
    let architecture = plugin.architectures()[0].clone();
    let decode = |before: &[u8]| {
        let batch = plugin.decode(&request(&architecture, before), || Duration::ZERO);
        batch.map(|batch| batch[0].text.clone())
    };
    assert_eq!(decode(&[0; 600]), Ok("A".to_owned()));
    assert_eq!(decode(&[0; 601]), Err(Rejection::InputSize));
}

#[test]
fn a_profile_answer_is_checked() {
    let facts = MachineFacts {
        format: MachineFormat::Elf,
        machine: MACHINE.into(),
        subtype: 0,
        flags: 7,
        wide: true,
        endian: Endian::Big,
    };
    let choose = |body: Option<Vec<u8>>| {
        let guest = Guest {
            profile: body,
            ..replying("I 2 ok A\n")
        };
        let plugin = guest.load().unwrap();
        let architecture = plugin.architectures()[0].clone();
        plugin.choose_profile(&architecture, &facts, || Duration::ZERO)
    };
    assert_eq!(choose(None), Ok(ProfileChoice::Declared));
    assert_eq!(choose(Some(i32_const(-1))), Ok(ProfileChoice::Declared));
    assert_eq!(choose(Some(i32_const(0))), Ok(ProfileChoice::Profile(0)));
    let refused = Err(Rejection::Decoded(
        "hiewbie_profile returned neither -2, -1 nor the index of a cpu= line",
    ));
    assert_eq!(choose(Some(i32_const(1))), refused);
    assert_eq!(choose(Some(i32_const(-3))), refused);
    assert_eq!(choose(Some(i32_const(-2))), Ok(ProfileChoice::Absent));
    // unreachable
    assert_eq!(choose(Some(vec![0x00])), Err(Rejection::Trap));
    // flags, 64-bit big-endian layout: local 4 is 7 and local 5 is 3.
    let mut body = vec![0x20, 4];
    body.extend(i32_const(7));
    body.extend([0x47, 0x20, 5]);
    body.extend(i32_const(3));
    body.extend([0x47, 0x72]);
    assert_eq!(choose(Some(body)), Ok(ProfileChoice::Profile(0)));
}

#[test]
fn a_plugin_declines_a_file_without_code_of_its_decoder() {
    let guest = Guest {
        profile: Some(i32_const(-2)),
        ..replying("I 2 ok OTHER\n")
    };
    let other = Arc::new(guest.load().unwrap());
    let image = images::elf(MACHINE, 1);
    // The next plugin with a `machine=` line for the file gets it.
    let mut editor = open(image.clone(), vec![Arc::clone(&other), toy()], CODE_OFFSET);
    assert_eq!(profile(&editor), Some("base"));
    assert_eq!(texts(&mut editor, 1)[0].1, "LDI R1, #1234");
    // Without one the file is as before, and the plugin does not stop.
    let mut editor = open(image, vec![other], CODE_OFFSET);
    assert_eq!(editor.machine_decoder().map(|found| found.name), None);
    assert!(editor.code_rows(1).is_err());
    let name = editor.contributed_architectures()[0].name;
    assert_eq!(editor.contributed_problem(name), None);
}

#[test]
fn exports_and_declarations_of_version_2_match() {
    let problem = |guest: Guest| match guest.load() {
        Err(Rejection::Manifest(problem)) => problem,
        other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
    };
    let five = Guest {
        decode_two: false,
        ..replying("I 2 ok A\n")
    };
    assert!(problem(five).starts_with("hiewbie_decode of decoder@2 takes"));
    let mut old = replying("I 2 ok A\n");
    old.manifest_contributions.points[0].version = 1;
    old.manifest_contributions.decoders[0].machines.clear();
    assert!(problem(old).starts_with("hiewbie_decode takes (i32, i64, i32, i32, i32)"));
    let mut unbound = Guest {
        profile: Some(i32_const(-1)),
        ..replying("I 2 ok A\n")
    };
    unbound.manifest_contributions.decoders[0].machines.clear();
    assert_eq!(
        problem(unbound),
        "hiewbie_profile needs a decoder with a cpu= line and a machine= line"
    );
}
