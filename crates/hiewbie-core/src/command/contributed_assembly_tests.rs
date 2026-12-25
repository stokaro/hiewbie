//! The assembler of a contributed decoder: dispatch, the checks of its reply,
//! its faults, and the edit that a reviewed candidate makes.

use std::sync::{Arc, Mutex};

use crate::address_map::{
    AddressMap, AddressMaps, ContributedAddressSpace, DocumentReader, MapChoice, MapCpu, MapRange,
    MapRequest, RangeAccess,
};
use crate::assembly::AssemblyError;
use crate::extensions::Signature;
use crate::formats::{Endian, VirtualAddress};
use crate::instructions::{
    AssembleRequest, AssemblyReply, BundleLayout, ContributedArchitecture, ContributedInstruction,
    ContributedName, ContributedProfile, ContributedStatus, CpuProfile, DecodeMode, DecodeRequest,
    DecodeStatus, Decoders, SlotBits,
};
use crate::{
    AssemblyPadding, AssemblySpan, Command, CommandScript, Document, Editor, Error, FileOffset,
    InstructionSearchStep, MemorySource, ViewMode,
};

const NOP: [u8; 2] = [0, 0];

/// What the toy plugin does wrong, if anything.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Fault {
    #[default]
    None,
    /// Every decode call fails.
    Decoder,
    /// The plugin declares no assembler.
    NoAssembler,
    /// The assembler refuses `nop`.
    NoNop,
    /// The assembler fails on `nop`.
    TrapNop,
    /// The assembler asks for the address of a number in every call.
    AsksAgain,
    /// `ask N` asks for the address of N once and then gives a `nop`.
    Asks,
    /// The decoder fails on the candidate of `trip` only.
    ReadBack,
}

/// The encoding of `trip`, which only the read-back of a candidate decodes.
const TRIP: [u8; 2] = [0xee, 0xee];

/// Profile, byte order, address and source of one assembler call.
type Asked = (Option<usize>, Endian, u64, String);

/// A toy instruction set with 16-bit addresses: `00 00` is `nop`, `01 vv` and
/// `03 vv` are `ldi 0xvv`, of which the assembler builds the first, and
/// `0C 00 lo hi` is `jmp 0xhilo`.
struct Toy {
    architectures: Vec<ContributedArchitecture>,
    fault: Fault,
    asked: Mutex<Vec<Asked>>,
    decoded: Mutex<usize>,
    /// The destination of every assembler call.
    destinations: Mutex<Vec<Option<i64>>>,
}

fn name() -> ContributedName {
    ContributedName::parse_architecture("toy.isa").unwrap()
}

fn mode() -> DecodeMode {
    DecodeMode::Contributed(name())
}

fn architecture() -> ContributedArchitecture {
    ContributedArchitecture {
        version: 2,
        name: name(),
        title: "Toy".into(),
        index: 0,
        longest: 4,
        alignment: 2,
        address_bits: 16,
        profiles: ["small", "big"]
            .iter()
            .map(|id| ContributedProfile {
                name: name().profile(id).unwrap(),
                title: (*id).into(),
            })
            .collect(),
        machines: Vec::new(),
        odd: Vec::new(),
        even: None,
        bundle: None,
        context: None,
        config: None,
        unit: 1,
        pointer_unit: 1,
    }
}

impl Toy {
    fn new(fault: Fault) -> Arc<Self> {
        Arc::new(Self {
            architectures: vec![architecture()],
            fault,
            asked: Mutex::new(Vec::new()),
            decoded: Mutex::new(0),
            destinations: Mutex::new(Vec::new()),
        })
    }

    fn asked(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        asked.iter().map(|call| call.3.clone()).collect()
    }
}

impl Decoders for Toy {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        *self.decoded.lock().unwrap() += 1;
        if self.fault == Fault::Decoder || (self.fault == Fault::ReadBack && request.bytes == TRIP)
        {
            return Err("module trapped".into());
        }
        let mut at = 0;
        let mut instructions = Vec::new();
        while at < request.bytes.len() && instructions.len() < request.count {
            let (length, status, text) = match request.bytes[at..] {
                [0, 0, ..] => (2, ContributedStatus::Decoded, "nop".into()),
                [1 | 3, value, ..] => (
                    2,
                    ContributedStatus::Decoded,
                    format!("ldi 0x{value:x} ; load {value}"),
                ),
                [0x0c, 0, low, high, ..] => (
                    4,
                    ContributedStatus::Decoded,
                    format!("jmp 0x{:x}", u16::from_le_bytes([low, high])),
                ),
                [0x0c, 0, ..] => (
                    request.bytes.len() - at,
                    ContributedStatus::Truncated,
                    String::new(),
                ),
                [_, _, ..] => (2, ContributedStatus::Unknown, String::new()),
                _ => (1, ContributedStatus::Truncated, String::new()),
            };
            at += length;
            instructions.push(ContributedInstruction {
                length,
                status,
                text,
                delay_slot: None,
                operands: Vec::new(),
                targets: Vec::new(),
            });
        }
        Ok(instructions)
    }

    fn assembles(&self, _architecture: &ContributedArchitecture) -> bool {
        self.fault != Fault::NoAssembler
    }

    fn assemble(&self, request: &AssembleRequest<'_>) -> Result<AssemblyReply, String> {
        self.asked.lock().unwrap().push((
            request.profile,
            request.endian,
            request.address.get(),
            request.source.to_owned(),
        ));
        self.destinations.lock().unwrap().push(request.destination);
        let number = |text: &str| {
            text.strip_prefix("0x")
                .and_then(|digits| u16::from_str_radix(digits, 16).ok())
        };
        if let (Fault::Asks, Some(operand)) = (self.fault, request.source.strip_prefix("ask 0x")) {
            return Ok(match request.destination {
                None => AssemblyReply::Number(i64::from_str_radix(operand, 16).unwrap()),
                Some(_) => AssemblyReply::Candidates(vec![NOP.to_vec()]),
            });
        }
        let (mnemonic, operand) = request
            .source
            .split_once(' ')
            .unwrap_or((request.source, ""));
        let candidates = match (mnemonic, number(operand)) {
            _ if self.fault == Fault::AsksAgain => return Ok(AssemblyReply::Number(0x10)),
            ("nop", None) if self.fault == Fault::TrapNop => return Err("module trapped".into()),
            ("nop", None) if self.fault != Fault::NoNop => vec![NOP.to_vec()],
            ("ldi", Some(value)) => vec![vec![1, value as u8]],
            ("jmp", Some(target)) => {
                let [low, high] = target.to_le_bytes();
                vec![vec![0x0c, 0, low, high]]
            }
            ("two", None) => vec![vec![1, 1], vec![3, 1]],
            ("trap", _) => return Err("module trapped".into()),
            ("none", _) => Vec::new(),
            ("half", _) => vec![vec![1, 1, 1]],
            ("lie", _) => vec![NOP.to_vec(), vec![0xff, 0xff]],
            ("trip", _) => vec![TRIP.to_vec()],
            ("short", _) => vec![vec![0x0c, 0]],
            _ => {
                return Ok(AssemblyReply::Refused(format!(
                    "Illegal instruction: {mnemonic}"
                )));
            }
        };
        Ok(AssemblyReply::Candidates(candidates))
    }
}

/// A raw file in Code with the toy decoder, at address 1000.
fn editor(bytes: &[u8], toy: &Arc<Toy>, read_only: bool) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), read_only);
    editor.set_decoders(Some(toy.clone()));
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(mode())))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

fn editing(bytes: &[u8]) -> (Editor<MemorySource>, Arc<Toy>) {
    let toy = Toy::new(Fault::None);
    let mut editor = editor(bytes, &toy, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    (editor, toy)
}

fn logical(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut bytes = vec![0; editor.document().len() as usize];
    let count = editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(count, bytes.len());
    bytes
}

fn goto(editor: &mut Editor<MemorySource>, offset: u64) {
    editor
        .dispatch(Command::Goto(FileOffset::new(offset)))
        .unwrap();
}

fn refused(editor: &mut Editor<MemorySource>, source: &str) -> String {
    match editor.assemble_at_cursor(source) {
        Err(Error::Assembly(AssemblyError::Refused(reason))) => reason,
        other => panic!("{source:?}: {other:?}"),
    }
}

fn preview(
    editor: &mut Editor<MemorySource>,
    source: &str,
    span: AssemblySpan,
    padding: AssemblyPadding,
) -> Result<crate::AssemblyPatch, Error> {
    editor.preview_assembly_patch(source, 0, span, padding)
}

/// Neither bytes nor history changed.
fn untouched(editor: &mut Editor<MemorySource>, original: &[u8]) {
    assert_eq!(logical(editor), original);
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
    assert!(!editor.document_mut().undo().unwrap());
}

#[test]
fn the_typed_instruction_goes_to_the_assembler_of_the_plugin() {
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&[0; 8], &toy, false);
    goto(&mut editor, 2);
    assert_eq!(
        editor.assemble_at_cursor("  ldi 0x2a ").unwrap(),
        [[1, 0x2a]]
    );
    assert_eq!(editor.assemble_at_cursor("two").unwrap(), [[1, 1], [3, 1]]);
    editor
        .dispatch(Command::SetCpuProfile(Some(CpuProfile::Contributed(
            name().profile("big").unwrap(),
        ))))
        .unwrap();
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    editor.assemble_at_cursor("nop").unwrap();
    let asked = toy.asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [
            (None, Endian::Little, 0x1002, "ldi 0x2a".to_owned()),
            (None, Endian::Little, 0x1002, "two".to_owned()),
            (Some(1), Endian::Big, 0x1002, "nop".to_owned()),
        ]
    );
    assert_eq!(editor.instruction_alignment(mode()), 2);
    assert_eq!(editor.instruction_alignment(DecodeMode::Aarch64), 4);
}

#[test]
fn a_refusal_is_the_text_of_the_plugin_and_stops_nothing() {
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&[0; 8], &toy, false);
    let error = editor.assemble_at_cursor("add 0x1").unwrap_err();
    assert_eq!(error.to_string(), "Illegal instruction: add");
    assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [NOP]);
    // The host answers these itself.
    for source in ["", "   ", "ldi 0x1\tx", "ldi é"] {
        assert!(
            matches!(
                editor.assemble_at_cursor(source),
                Err(Error::Assembly(AssemblyError::Syntax(
                    "Type one instruction"
                )))
            ),
            "{source:?}"
        );
    }
    assert!(matches!(
        editor.assemble_at_cursor(&"x".repeat(257)),
        Err(Error::Assembly(AssemblyError::SourceLimit))
    ));
    assert_eq!(toy.asked(), ["add 0x1", "nop"]);
}

#[test]
fn a_fault_stops_the_assembler_and_leaves_the_decoder() {
    for (source, reason) in [
        ("trap", "module trapped"),
        (
            "none",
            "invalid assembler reply: the reply has no candidate",
        ),
        (
            "half",
            "invalid assembler reply: a candidate is not a multiple of the alignment",
        ),
    ] {
        let toy = Toy::new(Fault::None);
        let mut editor = editor(&[1, 0x2a, 0, 0], &toy, false);
        assert_eq!(
            refused(&mut editor, source),
            format!("The assembler of toy failed: {reason}")
        );
        let stopped = format!("The assembler of toy stopped for this document: {reason}");
        assert_eq!(refused(&mut editor, "nop"), stopped);
        assert_eq!(toy.asked(), [source]);
        // Code still decodes, and the user can still open the field to read
        // why it gives no bytes.
        assert_eq!(editor.contributed_problem(name()), None);
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, site) = editor.assembly_site().unwrap();
        assert_eq!(
            (site.status, site.text.as_str()),
            (DecodeStatus::Decoded, "ldi 0x2a")
        );
        assert_eq!(refused(&mut editor, "nop"), stopped);
        // The plugin that is loaded again stays stopped.
        editor.set_decoders(Some(toy.clone()));
        assert_eq!(refused(&mut editor, "nop"), stopped);
    }
}

/// In Edit with a base, a plain destination is a file offset. It is moved to
/// its address and not cut to 32 bits, unless the decoder has short addresses
/// and keeps its own numbers in the rows.
#[test]
fn a_plain_destination_moves_as_the_rows_show_it() {
    for (bits, source, address) in [
        (32, "ask 0x4", 0x1004),
        (32, "ask 0x100000004", 0x1_0000_1004),
        (16, "ask 0x4", 4),
    ] {
        let mut toy = Toy::new(Fault::Asks);
        Arc::get_mut(&mut toy).unwrap().architectures[0].address_bits = bits;
        let mut editor = editor(&[0; 8], &toy, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        editor.assemble_at_cursor(source).unwrap();
        assert_eq!(
            *toy.destinations.lock().unwrap(),
            [None, Some(address)],
            "{bits} {source}"
        );
    }
}

#[test]
fn an_assembler_that_asks_for_a_number_twice_stops() {
    let toy = Toy::new(Fault::AsksAgain);
    let original = [1, 0x2a, 0, 0];
    let mut editor = editor(&original, &toy, false);
    let reason = "invalid assembler reply: it asks for a number twice";
    assert_eq!(
        refused(&mut editor, "jmp 0x10"),
        format!("The assembler of toy failed: {reason}")
    );
    assert_eq!(toy.asked(), ["jmp 0x10", "jmp 0x10"]);
    assert_eq!(
        refused(&mut editor, "nop"),
        format!("The assembler of toy stopped for this document: {reason}")
    );
    untouched(&mut editor, &original);
}

#[test]
fn an_encoding_that_the_decoder_does_not_read_back_is_refused_alone() {
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&[0; 8], &toy, false);
    for (source, hex) in [("lie", "FFFF"), ("short", "0C00")] {
        assert_eq!(
            refused(&mut editor, source),
            format!("The assembler of toy failed: the decoder does not read {hex} back")
        );
    }
    assert_eq!(editor.assemble_at_cursor("nop").unwrap(), [NOP]);
    assert_eq!(editor.contributed_problem(name()), None);
}

#[test]
fn a_fault_of_the_decoder_at_the_read_back_stops_the_plugin() {
    let original = [0, 0, 0, 0];
    let toy = Toy::new(Fault::ReadBack);
    let mut editor = editor(&original, &toy, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let (_, site) = editor.assembly_site().unwrap();
    assert_eq!(site.status, DecodeStatus::Decoded);
    let stopped = "toy stopped for this document: module trapped";
    assert_eq!(refused(&mut editor, "trip"), stopped);
    let problem = editor.contributed_problem(name());
    assert_eq!(problem.as_deref(), Some(stopped));
    let calls = *toy.decoded.lock().unwrap();
    // Neither half of the plugin is asked again.
    assert_eq!(refused(&mut editor, "nop"), stopped);
    let (_, site) = editor.assembly_site().unwrap();
    assert_eq!(site.status, DecodeStatus::Data);
    assert_eq!(*toy.decoded.lock().unwrap(), calls);
    assert_eq!(toy.asked(), ["trip"]);
    untouched(&mut editor, &original);
}

#[test]
fn a_stopped_plugin_says_why_it_cannot_assemble() {
    let toy = Toy::new(Fault::Decoder);
    let mut editor = editor(&[0; 8], &toy, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    // The row cannot be decoded, which stops the plugin.
    let (_, site) = editor.assembly_site().unwrap();
    assert_eq!((site.status, site.text.as_str()), (DecodeStatus::Data, ""));
    assert_eq!(
        refused(&mut editor, "nop"),
        "toy stopped for this document: module trapped"
    );
    assert!(toy.asked().is_empty());
}

#[test]
fn the_address_must_fit_the_architecture() {
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&[0; 8], &toy, false);
    goto(&mut editor, 1);
    assert_eq!(
        refused(&mut editor, "nop"),
        "The address is not a multiple of 2 bytes"
    );
    goto(&mut editor, 0);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1_0000)))
        .unwrap();
    assert_eq!(
        refused(&mut editor, "nop"),
        "address does not fit the 16-bit addresses of Toy"
    );
    assert!(toy.asked().is_empty());
}

#[test]
fn a_decoder_without_an_assembler_offers_none() {
    let mut configured = architecture();
    configured.config = Some("Profile".into());
    let mut bundled = architecture();
    bundled.bundle = Some(BundleLayout {
        bytes: 4,
        slots: vec![SlotBits {
            first: 0,
            count: 16,
        }],
    });
    for (architecture, fault) in [
        (architecture(), Fault::NoAssembler),
        (configured, Fault::None),
        (bundled, Fault::None),
    ] {
        let toy = Arc::new(Toy {
            architectures: vec![architecture],
            fault,
            asked: Mutex::new(Vec::new()),
            decoded: Mutex::new(0),
            destinations: Mutex::new(Vec::new()),
        });
        let mut editor = editor(&[0; 8], &toy, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        for error in [
            editor.assembly_site().map(|_| ()).unwrap_err(),
            editor.assemble_at_cursor("nop").map(|_| ()).unwrap_err(),
            editor.dispatch(Command::OpenAssembly).unwrap_err(),
        ] {
            assert_eq!(
                error.to_string(),
                "No assembler for this architecture and byte order"
            );
        }
        assert!(toy.asked().is_empty());
    }
}

#[test]
fn the_field_starts_with_the_row_without_its_comment() {
    // The assembler builds 01 2A for this text, and 03 2A is stored.
    let original = [3, 0x2a, 0, 0];
    let (mut editor, _) = editing(&original);
    let (at, site) = editor.assembly_site().unwrap();
    assert_eq!((at, site.text.as_str()), (mode(), "ldi 0x2a"));
    // The unchanged text keeps the stored bytes.
    assert_eq!(
        editor.assemble_patch_candidates("ldi 0x2a").unwrap(),
        [[3, 0x2a], [1, 0x2a]]
    );
    let kept = preview(
        &mut editor,
        "ldi 0x2a",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap();
    assert_eq!(kept.replacement(), [3, 0x2a]);
    assert_eq!(
        editor.assemble_patch_candidates("ldi 0x2b").unwrap(),
        [[1, 0x2b]]
    );
    untouched(&mut editor, &original);
}

#[test]
fn a_longer_encoding_overwrites_the_next_instruction_in_one_undo_step() {
    let original = [0, 0, 1, 2, 0, 0];
    let (mut editor, _) = editing(&original);
    let patch = preview(
        &mut editor,
        "jmp 0x1234",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap();
    assert_eq!(patch.range().len, 4);
    assert_eq!(patch.following(), 2);
    assert_eq!(patch.original(), &original[..4]);
    assert_eq!(patch.replacement(), [0x0c, 0, 0x34, 0x12]);

    // The current instruction alone has no room for it.
    let error = preview(
        &mut editor,
        "jmp 0x1234",
        AssemblySpan::Explicit(2),
        AssemblyPadding::Preserve,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Encoding needs 4 bytes. The selected span allows 2."),
        "{error}"
    );
    untouched(&mut editor, &original);

    editor.apply_assembly_patch(&patch).unwrap();
    let changed = [0x0c, 0, 0x34, 0x12, 0, 0];
    assert_eq!(logical(&mut editor), changed);
    assert_eq!(editor.cursor(), FileOffset::new(4));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document_mut().undo().unwrap());
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(&mut editor), changed);
}

#[test]
fn an_encoding_past_the_end_of_the_file_is_refused() {
    let original = [0, 0];
    let (mut editor, _) = editing(&original);
    let error = preview(
        &mut editor,
        "jmp 0x0",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("The file ends after 2."),
        "{error}"
    );
    untouched(&mut editor, &original);
    assert!(
        preview(
            &mut editor,
            "nop",
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .is_ok()
    );
}

/// A map of ranges, each with its first and last address and file offset.
struct Banks(Vec<ContributedAddressSpace>, &'static [(u64, u64, u64)]);

impl Banks {
    /// The first four bytes are at 1000 and the next four at 3000.
    fn new() -> Arc<Self> {
        Self::of(&[(0x1000, 0x1003, 0), (0x3000, 0x3003, 4)])
    }

    /// The bytes 0, 1, 4 and 5 are at their offsets from 1000, and the
    /// addresses 1002 and 1003 show the bytes 6 and 7.
    fn reordered() -> Arc<Self> {
        Self::of(&[
            (0x1000, 0x1001, 0),
            (0x1002, 0x1003, 6),
            (0x1004, 0x1005, 4),
        ])
    }

    fn of(ranges: &'static [(u64, u64, u64)]) -> Arc<Self> {
        let space = ContributedAddressSpace {
            name: ContributedName::parse_architecture("banks.cpu").unwrap(),
            title: "Banks".into(),
            address_bits: 16,
            signatures: vec![Signature {
                offset: FileOffset::new(0),
                bytes: vec![0, 0],
                any: 0,
            }],
            code: None,
            label: None,
        };
        Arc::new(Self(vec![space], ranges))
    }
}

impl AddressMaps for Banks {
    fn spaces(&self) -> &[ContributedAddressSpace] {
        &self.0
    }

    fn map(
        &self,
        _request: &MapRequest<'_>,
        _read: &mut DocumentReader<'_>,
    ) -> Result<AddressMap, String> {
        let range = |&(start, end, file): &(u64, u64, u64)| MapRange {
            start,
            end,
            slot: None,
            file: Some(FileOffset::new(file)),
            access: RangeAccess {
                read: true,
                execute: true,
                write: false,
            },
        };
        Ok(AddressMap {
            ranges: self.1.iter().map(range).collect(),
            slots: Vec::new(),
            banks: Vec::new(),
            mirrors: Vec::new(),
            vectors: Vec::new(),
            notes: Vec::new(),
            cpu: MapCpu::Default,
        })
    }
}

#[test]
fn an_encoding_does_not_cross_the_ranges_of_a_map() {
    let original = [0, 0, 0, 0, 0, 0, 0, 0];
    let toy = Toy::new(Fault::None);
    let mut editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
    editor.set_decoders(Some(toy));
    editor.set_address_maps(Some(Banks::new()));
    editor
        .dispatch(Command::SetAddressMap(MapChoice::Selected(
            ContributedName::parse_architecture("banks.cpu").unwrap(),
        )))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(mode())))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    goto(&mut editor, 2);
    let error = preview(
        &mut editor,
        "jmp 0x0",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Assembly span lacks a contiguous, unambiguous virtual mapping"),
        "{error}"
    );
    untouched(&mut editor, &original);
    goto(&mut editor, 4);
    let patch = preview(
        &mut editor,
        "jmp 0x0",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap();
    assert_eq!(patch.address(), VirtualAddress::new(0x3000));

    // The built-in assemblers have the same rule.
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    goto(&mut editor, 3);
    let error = preview(
        &mut editor,
        "mov eax,1",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Assembly span lacks a contiguous, unambiguous virtual mapping"),
        "{error}"
    );
    untouched(&mut editor, &original);
}

/// The two ends of a span continue each other, and the bytes between them
/// are elsewhere.
#[test]
fn an_encoding_needs_every_byte_of_the_span_at_its_address() {
    let original = [0, 0, 0, 0, 0, 0, 0, 0];
    let toy = Toy::new(Fault::None);
    let mut editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
    editor.set_decoders(Some(toy));
    editor.set_address_maps(Some(Banks::reordered()));
    editor
        .dispatch(Command::SetAddressMap(MapChoice::Selected(
            ContributedName::parse_architecture("banks.cpu").unwrap(),
        )))
        .unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(mode())))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let error = preview(
        &mut editor,
        "nop",
        AssemblySpan::Explicit(6),
        AssemblyPadding::Preserve,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Assembly span lacks a contiguous, unambiguous virtual mapping"),
        "{error}"
    );
    untouched(&mut editor, &original);
}

#[test]
fn the_rest_of_a_span_takes_the_nop_of_the_plugin() {
    let original = [0x0c, 0, 0, 0, 1, 2, 1, 2];
    let (mut editor, toy) = editing(&original);
    let nop = |editor: &mut Editor<MemorySource>, span| {
        preview(editor, "ldi 0x5", span, AssemblyPadding::Nop)
    };
    let patch = nop(&mut editor, AssemblySpan::CurrentInstruction).unwrap();
    assert_eq!(patch.replacement(), [1, 5, 0, 0]);
    assert_eq!(toy.asked(), ["ldi 0x5", "nop"]);
    // The plugin reads `nop` at address 0.
    assert_eq!(toy.asked.lock().unwrap()[1].2, 0);
    let patch = nop(&mut editor, AssemblySpan::Explicit(6)).unwrap();
    assert_eq!(patch.replacement(), [1, 5, 0, 0, 0, 0]);
    let error = nop(&mut editor, AssemblySpan::Explicit(5)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("NOP padding does not fit the selected span"),
        "{error}"
    );
    untouched(&mut editor, &original);

    let toy = Toy::new(Fault::NoNop);
    let mut editor = self::editor(&original, &toy, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let error = nop(&mut editor, AssemblySpan::CurrentInstruction).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("NOP padding is unavailable in this profile"),
        "{error}"
    );
    untouched(&mut editor, &original);

    // A fault of the assembler says why.
    let toy = Toy::new(Fault::TrapNop);
    let mut editor = self::editor(&original, &toy, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let error = nop(&mut editor, AssemblySpan::CurrentInstruction).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("The assembler of toy failed: module trapped"),
        "{error}"
    );
    untouched(&mut editor, &original);
}

#[test]
fn the_nop_command_fills_the_instruction_with_the_nop_of_the_plugin() {
    let original = [0x0c, 0, 0, 0, 1, 2];
    let (mut editor, _) = editing(&original);
    editor.dispatch(Command::NopInstruction).unwrap();
    assert_eq!(logical(&mut editor), [0, 0, 0, 0, 1, 2]);
    assert_eq!(editor.cursor(), FileOffset::new(0));
    goto(&mut editor, 4);
    editor.dispatch(Command::NopInstruction).unwrap();
    assert_eq!(logical(&mut editor), [0; 6]);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), [0, 0, 0, 0, 1, 2]);
}

#[test]
fn a_recorded_instruction_replays_without_the_assembler() {
    let original = [0, 0, 1, 2, 0, 0];
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&original, &toy, false);
    editor.begin_recording().unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let patch = preview(
        &mut editor,
        "jmp 0x1234",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Preserve,
    )
    .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
    let recording = editor.finish_recording().unwrap();
    let script = CommandScript::decode(&serde_json::to_vec(&recording).unwrap()).unwrap();
    let [begin, replay]: [_; 2] = script.prepare().unwrap().try_into().unwrap();
    assert_eq!(replay.id(), "edit.replay-assembly");

    let toy = Toy::new(Fault::None);
    let mut copy = self::editor(&original, &toy, false);
    copy.dispatch(begin).unwrap();
    copy.dispatch(replay).unwrap();
    assert_eq!(logical(&mut copy), [0x0c, 0, 0x34, 0x12, 0, 0]);
    assert!(toy.asked().is_empty());
}

#[test]
fn a_replay_makes_the_nop_padding_again_with_the_loaded_assembler() {
    let original = [0x0c, 0, 0, 0, 1, 2];
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&original, &toy, false);
    editor.begin_recording().unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let patch = preview(
        &mut editor,
        "ldi 0x5",
        AssemblySpan::CurrentInstruction,
        AssemblyPadding::Nop,
    )
    .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
    let recording = editor.finish_recording().unwrap();
    let script = CommandScript::decode(&serde_json::to_vec(&recording).unwrap()).unwrap();
    let commands = script.prepare().unwrap();

    let toy = Toy::new(Fault::None);
    let mut copy = self::editor(&original, &toy, false);
    for command in commands.clone() {
        copy.dispatch(command).unwrap();
    }
    assert_eq!(logical(&mut copy), [1, 5, 0, 0, 1, 2]);
    assert_eq!(toy.asked(), ["nop"]);

    // Without a `nop` the recorded instruction is not written either.
    let toy = Toy::new(Fault::NoNop);
    let mut copy = self::editor(&original, &toy, false);
    let [begin, replay]: [_; 2] = commands.try_into().unwrap();
    copy.dispatch(begin).unwrap();
    let error = copy.dispatch(replay).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("NOP padding is unavailable in this profile"),
        "{error}"
    );
    untouched(&mut copy, &original);
}

#[test]
fn a_read_only_document_takes_no_instruction() {
    let original = [0, 0, 0, 0];
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&original, &toy, true);
    assert!(matches!(
        editor.dispatch(Command::BeginEdit),
        Err(Error::ReadOnly)
    ));
    assert!(editor.assemble_patch_candidates("nop").is_err());
    assert!(
        preview(
            &mut editor,
            "nop",
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .is_err()
    );
    untouched(&mut editor, &original);
}

#[test]
fn instruction_search_does_not_use_the_assembler() {
    let toy = Toy::new(Fault::None);
    let mut editor = editor(&[0; 8], &toy, false);
    assert!(matches!(
        editor.assemble_search_instruction("nop", mode()),
        Err(Error::Assembly(AssemblyError::UnsupportedProfile))
    ));
    assert!(matches!(
        editor.instruction_mask_request("nop", mode(), InstructionSearchStep::Command),
        Err(Error::InvalidPattern(
            "a plugin decoder has no instruction search"
        ))
    ));
    assert!(toy.asked().is_empty());
}
