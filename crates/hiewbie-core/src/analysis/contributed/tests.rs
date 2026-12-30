//! A contributed decoder drives Code rows, branch following and stepping, and
//! its failure leaves data rows with the reason.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::formats::VirtualAddress;
use crate::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedName, ContributedProfile,
    ContributedStatus, CpuProfile, DecodeMode, DecodeRequest, DecodeStatus, Decoders, StaticTarget,
    TargetKind,
};
use crate::object_images as objects;
use crate::{
    Command, Document, Editor, Effect, FileOffset, MemorySource, ReferenceListProgress,
    SearchProgress, ViewMode,
};

/// How the toy decoder answers.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Behavior {
    Decode,
    Fail,
    /// A length that the declaration does not allow.
    TooLong,
    /// Fail after this many calls.
    FailAfter(usize),
}

/// A toy instruction set with two-byte big-endian words and 12-bit
/// addresses: `1nnn` is `JP nnn`, `Annn` is `LD I, nnn`, `00E0` is `CLS`.
struct Toy {
    architectures: Vec<ContributedArchitecture>,
    behavior: Behavior,
    profiles: Mutex<Vec<Option<usize>>>,
}

fn name() -> ContributedName {
    ContributedName::parse_architecture("toy.chip").unwrap()
}

impl Toy {
    fn new(behavior: Behavior) -> Arc<Self> {
        Arc::new(Self {
            architectures: vec![ContributedArchitecture {
                name: name(),
                title: "Toy".into(),
                version: 1,
                index: 0,
                longest: 2,
                alignment: 2,
                address_bits: 12,
                profiles: vec![ContributedProfile {
                    name: name().profile("wide").unwrap(),
                    title: "Wide".into(),
                }],
                machines: Vec::new(),
                odd: Vec::new(),
                elf_code: None,
                bundle: None,
                context: None,
                config: None,
                unit: 1,
                pointer_unit: 1,
                even: None,
            }],
            behavior,
            profiles: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> usize {
        self.profiles.lock().unwrap().len()
    }
}

impl Decoders for Toy {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        self.profiles.lock().unwrap().push(request.profile);
        match self.behavior {
            Behavior::Fail => return Err("module trapped".into()),
            Behavior::TooLong => {
                return Ok(vec![ContributedInstruction {
                    length: 3,
                    status: ContributedStatus::Decoded,
                    text: "X".into(),
                    delay_slot: None,
                    operands: Vec::new(),
                    targets: Vec::new(),
                }]);
            }
            Behavior::FailAfter(calls) if self.calls() > calls => {
                return Err("module trapped".into());
            }
            Behavior::Decode | Behavior::FailAfter(_) => {}
        }
        let mut instructions = Vec::new();
        let mut words = request.bytes.chunks(2).take(request.count);
        let mut address = request.address.get();
        for word in &mut words {
            let instruction = match *word {
                [high, low] => {
                    let value = u16::from_be_bytes([high, low]);
                    let target = u64::from(value & 0x0fff);
                    let (text, targets) = match value >> 12 {
                        0x1 => (
                            format!("JP {target:03X}"),
                            vec![StaticTarget {
                                kind: TargetKind::Jump,
                                address: VirtualAddress::new(target),
                                odd: false,
                            }],
                        ),
                        0xa => (
                            format!("LD I, {target:03X}"),
                            vec![StaticTarget {
                                kind: TargetKind::Read,
                                address: VirtualAddress::new(target),
                                odd: false,
                            }],
                        ),
                        _ if value == 0x00e0 => ("CLS".into(), Vec::new()),
                        _ => (String::new(), Vec::new()),
                    };
                    ContributedInstruction {
                        length: 2,
                        status: if text.is_empty() {
                            ContributedStatus::Unknown
                        } else {
                            ContributedStatus::Decoded
                        },
                        text,
                        delay_slot: None,
                        operands: Vec::new(),
                        targets,
                    }
                }
                _ => ContributedInstruction {
                    length: 1,
                    status: ContributedStatus::Truncated,
                    text: String::new(),
                    delay_slot: None,
                    operands: Vec::new(),
                    targets: Vec::new(),
                },
            };
            address += instruction.length as u64;
            instructions.push(instruction);
        }
        let _ = address;
        Ok(instructions)
    }
}

/// A program at 200h: JP 206, CLS, LD I 208, JP 200, F090 (unknown), a
/// trailing byte.
const PROGRAM: [u8; 11] = [
    0x12, 0x06, 0x00, 0xe0, 0xa2, 0x08, 0x12, 0x00, 0xf0, 0x90, 0x12,
];

fn editor(decoders: Arc<Toy>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(PROGRAM.to_vec())), false);
    editor.set_decoders(Some(decoders));
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x200)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(
            DecodeMode::Contributed(name()),
        )))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

fn texts(editor: &mut Editor<MemorySource>) -> Vec<String> {
    editor
        .code_rows(16)
        .unwrap()
        .into_iter()
        .map(|row| row.instruction.text)
        .collect()
}

fn fixed_width_guest(behavior: Behavior) -> Arc<Toy> {
    let mut toy = Toy::new(behavior);
    let arch = &mut Arc::get_mut(&mut toy).unwrap().architectures[0];
    arch.version = 2;
    arch.elf_code = Some(Arc::new(crate::instructions::ElfCode {
        machine: 0x1234,
        ident: [2, 1, 1, 0, 0],
        flags: 0,
        section: ".toy".into(),
        kind: 1,
        bytes: vec![1],
    }));
    toy
}

fn branch_preview(editor: &mut Editor<MemorySource>) -> String {
    let rows = editor.code_rows(16).unwrap();
    editor
        .inspect_code(
            crate::InspectorSpace::code(180, 23, 104).unwrap(),
            rows.first(),
            false,
        )
        .lines
        .join("\n")
}

#[test]
fn the_destination_batch_is_cached_only_for_the_current_revision() {
    let toy = fixed_width_guest(Behavior::Decode);
    let mut editor = editor(toy.clone());
    let first = branch_preview(&mut editor);
    assert!(first.contains("JP 200"), "{first}");
    assert!(!first.contains("Undecoded bytes"), "{first}");
    assert_eq!(toy.calls(), 2);
    assert_eq!(branch_preview(&mut editor), first);
    assert_eq!(toy.calls(), 2);
    editor
        .document_mut()
        .overwrite(FileOffset::new(6), &[0, 0xe0])
        .unwrap();
    let edited = branch_preview(&mut editor);
    assert!(edited.contains("CLS"), "{edited}");
    assert!(!edited.contains("JP 200"), "{edited}");
    assert_eq!(toy.calls(), 4);
    assert_eq!(editor.cursor(), FileOffset::new(0));
}

#[test]
fn a_failed_destination_batch_stops_the_guest_and_preserves_the_document() {
    let toy = fixed_width_guest(Behavior::FailAfter(1));
    let mut editor = editor(toy.clone());
    assert!(branch_preview(&mut editor).contains("Preview unavailable"));
    assert!(
        editor
            .contributed_problem(name())
            .unwrap()
            .contains("trapped")
    );
    assert!(texts(&mut editor)[0].starts_with("db 0x12, 0x06"));
    assert_eq!(toy.calls(), 2);
    assert!(!editor.document().is_dirty());
}

#[test]
fn a_contributed_decoder_drives_code_rows_and_branches() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = editor(toy.clone());
    let rows = editor.code_rows(16).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| (
                row.offset.get(),
                row.instruction.address.get(),
                row.instruction.text.as_str(),
                row.instruction.status,
                row.branch_number,
            ))
            .collect::<Vec<_>>(),
        [
            (0, 0x200, "JP 206", DecodeStatus::Decoded, Some(1)),
            (2, 0x202, "CLS", DecodeStatus::Decoded, None),
            (4, 0x204, "LD I, 208", DecodeStatus::Decoded, Some(2)),
            (6, 0x206, "JP 200", DecodeStatus::Decoded, Some(3)),
            (8, 0x208, "#UNK", DecodeStatus::Unknown, None),
            (10, 0x20a, "#TRUNC", DecodeStatus::Truncated, None),
        ]
    );
    assert!(
        rows.iter()
            .all(|row| row.mode == Some(DecodeMode::Contributed(name())) && row.mapped)
    );
    assert_eq!(rows[0].instruction.bytes(), [0x12, 0x06]);
    assert_eq!(rows[0].branch_label, Some('1'));
    // The cache serves the second screen and the same rows after a step.
    assert_eq!(toy.calls(), 1);
    let _ = editor.code_rows(16).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    assert_eq!(texts(&mut editor)[0], "CLS");
    assert_eq!(toy.calls(), 1);

    // A jump follows the file's own mapping: 206h is offset 6. The numbers
    // are those of the rows last shown.
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    let _ = editor.code_rows(16).unwrap();
    // The target goes to the first row, also when it is on the screen, as
    // HIEW does for x86.
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(FileOffset::new(6))
    );
    assert_eq!(editor.cursor(), FileOffset::new(6));
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(
        editor.decode_context().mode,
        Some(DecodeMode::Contributed(name()))
    );
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0));
    let _ = editor.code_rows(16).unwrap();
    // A read opens its data in Hex.
    editor.dispatch(Command::FollowBranch(2)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(8));
    assert_eq!(editor.mode(), ViewMode::Hex);
    assert!(!editor.document().is_dirty());
}

/// Two sections of an object file. The first has a jump inside it at 40h, a
/// jump to the other section, a jump that a relocation changes, and `CLS`.
fn object_file() -> Vec<u8> {
    let sections = [
        objects::Section {
            name: "one",
            code: &[0x10, 0x44, 0x10, 0x48, 0x10, 0x40, 0x00, 0xe0],
            relocated: &[4],
        },
        objects::Section {
            name: "two",
            code: &[0x10, 0x4a, 0x00, 0xe0],
            relocated: &[],
        },
    ];
    let object = objects::Object {
        machine: 0x7070,
        wide: true,
        big: false,
        flags: 0,
    };
    objects::elf_object(object, &sections)
}

fn object_editor(image: Vec<u8>, at: u64) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
    editor.set_decoders(Some(Toy::new(Behavior::Decode)));
    editor
        .dispatch(Command::SetDecodeMode(Some(
            DecodeMode::Contributed(name()),
        )))
        .unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

fn keys(editor: &mut Editor<MemorySource>, rows: usize) -> Vec<(String, Option<usize>, bool)> {
    let rows = editor.code_rows(rows).unwrap();
    rows.into_iter()
        .map(|row| {
            (
                row.instruction.text,
                row.branch_number,
                row.branch_outside_file,
            )
        })
        .collect()
}

#[test]
fn a_branch_inside_a_section_of_an_object_file_can_be_followed() {
    let mut editor = object_editor(object_file(), 0x40);
    let row = |text: &str, number, marked| (text.to_owned(), number, marked);
    assert_eq!(
        keys(&mut editor, 6),
        [
            row("JP 044", Some(1), false),
            row("JP 048", None, true),
            row("JP 040", None, true),
            row("CLS", None, false),
            row("JP 04A", Some(2), false),
            row("CLS", None, false),
        ]
    );
    for (number, target) in [(1, 0x44), (2, 0x4a)] {
        editor.dispatch(Command::FollowBranch(number)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(target));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x40));
        let _ = editor.code_rows(6).unwrap();
    }
    assert!(editor.dispatch(Command::FollowBranch(3)).is_err());
}

#[test]
fn a_search_in_an_object_file_counts_from_the_start_of_the_section() {
    let section = |name, code| objects::Section {
        name,
        code,
        relocated: &[],
    };
    let object = objects::Object {
        machine: 0x7070,
        wide: true,
        big: false,
        flags: 0,
    };
    // JP 045, CLS, CLS at an odd file offset.
    let code = [0x10, 0x45, 0x00, 0xe0, 0x00, 0xe0];
    let image = objects::elf_object(object, &[section("one", &[0]), section("two", &code)]);
    let mut editor = object_editor(image, 0x41);
    assert_eq!(
        keys(&mut editor, 1),
        [("JP 045".to_owned(), Some(1), false)]
    );
    editor
        .dispatch(Command::Goto(FileOffset::new(0x45)))
        .unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    while editor.step_reference_list(16).unwrap() == ReferenceListProgress::Scanning {}
    let list = editor.reference_list().unwrap();
    let hits: Vec<u64> = list
        .hits()
        .iter()
        .map(|hit| hit.source.offset.get())
        .collect();
    assert_eq!(hits, [0x41]);
}

#[test]
fn an_unreadable_relocation_table_leaves_the_branches_of_its_section_marked() {
    let mut image = object_file();
    // The size of the fourth section, the relocations of the first one.
    let table = u64::from_le_bytes(image[40..48].try_into().unwrap()) as usize;
    image[table + 3 * 64 + 32] += 1;
    let numbers = |at| {
        keys(&mut object_editor(image.clone(), at), 1)
            .into_iter()
            .map(|(_, number, marked)| (number, marked))
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers(0x40), [(None, true)]);
    assert_eq!(numbers(0x48), [(Some(1), false)]);
}

#[test]
fn a_profile_and_a_named_architecture_reach_the_decoder() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = editor(toy.clone());
    let _ = editor.code_rows(4).unwrap();
    let profile = name().profile("wide").unwrap();
    editor
        .dispatch(Command::SetCpuProfile(Some(CpuProfile::Contributed(
            profile,
        ))))
        .unwrap();
    let _ = editor.code_rows(4).unwrap();
    assert_eq!(*toy.profiles.lock().unwrap(), [None, Some(0)]);
    assert_eq!(
        editor.decode_context().cpu,
        Some(CpuProfile::Contributed(profile))
    );
    // Named requests use the same names.
    let mut arguments = Map::new();
    arguments.insert("mode".into(), Value::String("x86-16".into()));
    editor
        .dispatch_named("analysis.set-architecture", &arguments)
        .unwrap();
    assert_eq!(editor.decode_context().cpu, None);
    arguments.insert("mode".into(), Value::String("toy.chip".into()));
    editor
        .dispatch_named("analysis.set-architecture", &arguments)
        .unwrap();
    assert_eq!(
        editor.decode_context().mode,
        Some(DecodeMode::Contributed(name()))
    );
    let mut arguments = Map::new();
    arguments.insert("profile".into(), Value::String("toy.chip.none".into()));
    let error = editor
        .dispatch_named("analysis.set-cpu-profile", &arguments)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("No loaded extension declares the CPU profile toy.chip.none"),
        "{error}"
    );
    let mut arguments = Map::new();
    arguments.insert("mode".into(), Value::String("other.chip".into()));
    let error = editor
        .dispatch_named("analysis.set-architecture", &arguments)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("No loaded extension decodes other.chip")
    );
    assert_eq!(editor.contributed_architectures()[0].name, name());
}

#[test]
fn a_failing_decoder_stops_for_the_document_and_leaves_data_rows() {
    for (behavior, reason) in [
        (
            Behavior::Fail,
            "toy stopped for this document: module trapped",
        ),
        (
            Behavior::TooLong,
            "toy stopped for this document: invalid decoder reply: an instruction length is 0",
        ),
    ] {
        let toy = Toy::new(behavior);
        let mut editor = editor(toy.clone());
        let rows = editor.code_rows(16).unwrap();
        assert_eq!(rows.len(), 6);
        for row in &rows {
            assert_eq!(row.mode, None);
            assert_eq!(row.instruction.status, DecodeStatus::Data);
            assert!(
                row.instruction.text.contains(reason),
                "{}",
                row.instruction.text
            );
            assert_eq!(row.branch_number, None);
        }
        assert!(rows[0].instruction.text.starts_with("db 0x12, 0x06 ; "));
        assert_eq!(rows[5].instruction.length, 1);
        assert!(editor.contributed_problem(name()).unwrap().contains(reason));
        // It does not run again for this document.
        let _ = editor.code_rows(16).unwrap();
        assert_eq!(toy.calls(), 1);
        // The bytes and the other views stay as they were.
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        assert!(!editor.document().is_dirty());
        let mut bytes = [0; PROGRAM.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, PROGRAM);
        // Loading the same decoders again keeps it stopped; a new load
        // after an unload starts it again.
        editor.set_decoders(Some(toy.clone()));
        assert!(editor.contributed_problem(name()).is_some());
        editor.set_decoders(None);
        editor.set_decoders(Some(toy.clone()));
        assert_eq!(editor.contributed_problem(name()), None);
    }
}

#[test]
fn without_its_extension_an_architecture_shows_data_rows() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = editor(toy.clone());
    editor.set_decoders(None);
    let rows = editor.code_rows(16).unwrap();
    assert!(rows.iter().all(|row| {
        row.mode.is_none()
            && row
                .instruction
                .text
                .ends_with("; no loaded extension decodes toy.chip")
    }));
    // Without the declaration the host knows no alignment.
    assert_eq!(rows.len(), PROGRAM.len());
    assert_eq!(toy.calls(), 0);
    assert!(editor.contributed_architectures().is_empty());
}

#[test]
fn rows_past_the_declared_address_bits_are_data() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = editor(toy.clone());
    // Offset 4 is at 1000h, beyond 12 bits; the batch stops before it.
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0xffc)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(
            DecodeMode::Contributed(name()),
        )))
        .unwrap();
    let rows = editor.code_rows(16).unwrap();
    assert_eq!(rows[1].instruction.text, "CLS");
    assert!(
        rows[2]
            .instruction
            .text
            .ends_with("; address does not fit the 12-bit addresses of Toy")
    );
    // A jump at FFCh targets 206h, which this base does not map.
    assert_eq!(rows[0].instruction.text, "JP 206");
    assert_eq!(rows[0].branch_number, None);
    assert_eq!(toy.calls(), 1);
}

#[test]
fn code_steps_by_instruction_forward_and_by_the_declared_alignment_back() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = editor(toy);
    editor.dispatch(Command::MoveCode(3)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(6));
    // Back over the recorded walk, then to the places where an instruction
    // can start.
    editor.dispatch(Command::MoveCode(-1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(4));
    editor.dispatch(Command::Goto(FileOffset::new(9))).unwrap();
    for expected in [8, 6] {
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(expected));
    }
}

/// 2 KiB of code from address 0 with `JP 100` at 0 and at 700h.
/// A decoder of one-byte instructions that keeps the bytes in front of each
/// window.
struct Looking {
    architectures: Vec<ContributedArchitecture>,
    seen: Mutex<Vec<(u64, Vec<u8>)>>,
}

impl Decoders for Looking {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let call = (request.address.get(), request.before.to_vec());
        self.seen.lock().unwrap().push(call);
        let one = |byte: &u8| ContributedInstruction {
            length: 1,
            status: ContributedStatus::Decoded,
            text: format!("B {byte:02X}"),
            delay_slot: None,
            operands: Vec::new(),
            targets: Vec::new(),
        };
        Ok(request.bytes.iter().take(request.count).map(one).collect())
    }
}

#[test]
fn a_decoder_with_a_context_line_sees_that_many_bytes_in_front() {
    let image: Vec<u8> = (0..=255).collect();
    let base = 0x8000;
    let looking = |context| {
        let mut architecture = Toy::new(Behavior::Decode).architectures[0].clone();
        architecture.version = 2;
        architecture.address_bits = 24;
        architecture.context = context;
        Arc::new(Looking {
            architectures: vec![architecture],
            seen: Mutex::new(Vec::new()),
        })
    };
    for (context, most) in [(None, 2), (Some(100), 100)] {
        let decoders = looking(context);
        let mut editor = Editor::new(Document::new(MemorySource::new(image.clone())), false);
        editor.set_decoders(Some(decoders.clone()));
        for command in [
            Command::SetRawBase(VirtualAddress::new(base)),
            Command::SetDecodeMode(Some(DecodeMode::Contributed(name()))),
            Command::SetMode(ViewMode::Code),
        ] {
            editor.dispatch(command).unwrap();
        }
        for at in [0, 30, 200] {
            decoders.seen.lock().unwrap().clear();
            editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
            let _ = editor.code_rows(1).unwrap();
            let first = at.saturating_sub(most) as usize;
            let before = image[first..at as usize].to_vec();
            // The cache can have the row from an earlier window.
            for call in decoders.seen.lock().unwrap().iter() {
                assert_eq!(*call, (base + at, before.clone()), "{context:?} {at}");
            }
        }
        assert!(!decoders.seen.lock().unwrap().is_empty());
        // A reference scan gives the same bytes to each of its windows.
        decoders.seen.lock().unwrap().clear();
        open_list(&mut editor);
        while editor.step_reference_list(64).unwrap() == ReferenceListProgress::Scanning {}
        let seen = decoders.seen.lock().unwrap();
        assert!(seen.iter().any(|(address, _)| *address > base + 100));
        for (address, before) in seen.iter() {
            let at = address - base;
            let first = at.saturating_sub(most) as usize;
            assert_eq!(*before, image[first..at as usize], "{context:?} {at}");
        }
    }
}

fn scanned(toy: &Arc<Toy>) -> Editor<MemorySource> {
    let mut code = [0x00, 0xe0].repeat(0x400);
    for at in [0, 0x700] {
        code[at..at + 2].copy_from_slice(&[0x11, 0x00]);
    }
    let mut editor = Editor::new(Document::new(MemorySource::new(code)), false);
    editor.set_decoders(Some(toy.clone()));
    editor
        .dispatch(Command::SetDecodeMode(Some(
            DecodeMode::Contributed(name()),
        )))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x100)))
        .unwrap();
    editor
}

fn open_list(editor: &mut Editor<MemorySource>) {
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
}

fn hits(editor: &Editor<MemorySource>) -> Vec<u64> {
    let list = editor.reference_list().unwrap();
    list.hits()
        .iter()
        .map(|hit| hit.source.offset.get())
        .collect()
}

#[test]
fn one_step_of_a_reference_scan_makes_a_few_decoder_calls() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = scanned(&toy);
    open_list(&mut editor);
    // The first step ends at the hit in its first batch.
    assert_eq!(
        editor.step_reference_list(1 << 20).unwrap(),
        ReferenceListProgress::Scanning
    );
    assert_eq!(hits(&editor), [0]);
    assert_eq!(toy.calls(), 1);
    // 128 bytes for each call, whatever the budget is.
    assert_eq!(
        editor.step_reference_list(1 << 20).unwrap(),
        ReferenceListProgress::Scanning
    );
    assert_eq!(toy.calls(), 5);
    assert_eq!(editor.reference_list().unwrap().position().get(), 0x202);
    while editor.step_reference_list(1 << 20).unwrap() == ReferenceListProgress::Scanning {}
    assert_eq!(hits(&editor), [0, 0x700]);
    assert_eq!(
        editor.reference_list().unwrap().progress(),
        ReferenceListProgress::Complete
    );
}

#[test]
fn a_decoder_that_fails_ends_the_scan_and_keeps_its_hits() {
    let reason = "toy stopped for this document: module trapped";
    let toy = Toy::new(Behavior::FailAfter(6));
    let mut editor = scanned(&toy);
    open_list(&mut editor);
    while editor.step_reference_list(4096).unwrap() == ReferenceListProgress::Scanning {}
    let list = editor.reference_list().unwrap();
    assert_eq!(list.progress(), ReferenceListProgress::Incomplete);
    assert_eq!(list.incomplete_reason(), Some(reason));
    assert_eq!(hits(&editor), [0]);
    // The hit still opens, and Code says why it shows data.
    assert_eq!(
        editor.contributed_problem(name()).as_deref(),
        Some(reason),
        "the plugin stops as after a failure in Code"
    );
    editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
    assert_eq!(editor.cursor().get(), 0);
    let calls = toy.calls();
    for command in [
        Command::FindReferences,
        Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        },
    ] {
        assert_eq!(editor.dispatch(command).unwrap_err().to_string(), reason);
    }
    assert_eq!(toy.calls(), calls);

    // F6 stays on the last hit.
    let toy = Toy::new(Behavior::FailAfter(6));
    let mut editor = scanned(&toy);
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(4096).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(0)))
    );
    editor.dispatch(Command::NextReference).unwrap();
    let error = loop {
        match editor.step_search(4096) {
            Ok(progress) => assert!(
                matches!(progress, Some(SearchProgress::Pending { .. })),
                "{progress:?}"
            ),
            Err(error) => break error,
        }
    };
    assert_eq!(error.to_string(), reason);
    assert_eq!(editor.cursor().get(), 0);
    assert!(!editor.is_searching());
}

#[test]
fn a_reference_scan_ends_when_it_is_canceled_or_the_decoders_change() {
    let toy = Toy::new(Behavior::Decode);
    let mut editor = scanned(&toy);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x200)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert!(matches!(
        editor.step_search(4096).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.interrupt_search();
    let calls = toy.calls();
    assert!(!editor.is_searching());
    assert_eq!(editor.step_search(4096).unwrap(), None);
    assert_eq!(editor.cursor().get(), 0x200);
    assert_eq!(toy.calls(), calls);

    // Another set of decoders may decode the same bytes differently.
    editor.dispatch(Command::FindReferences).unwrap();
    editor.set_decoders(Some(Toy::new(Behavior::Decode)));
    assert_eq!(
        editor.step_search(4096).unwrap_err().to_string(),
        "document or decode profile changed during reference search"
    );
    open_list(&mut editor);
    editor.set_decoders(Some(toy));
    assert!(editor.reference_list().is_none());
}

#[path = "configured_tests.rs"]
mod configured;
