//! An extension's address map drives Goto with a dot, F5 Entry, branch
//! targets, mirrors, bank selection and history, and a broken map is
//! dropped with its reason while built-in formats keep their own mapping.

use std::sync::{Arc, Mutex};

use crate::address_map::{
    AddressMap, AddressMaps, BankSelection, ContributedAddressSpace, DocumentReader, MapBank,
    MapChoice, MapCode, MapCpu, MapMirror, MapRange, MapRequest, MapSlot, MapVector, RangeAccess,
};
use crate::extensions::Signature;
use crate::format_view::{ContributedFormatView, ViewChoice};
use crate::formats::VirtualAddress;
use crate::instructions::{
    ArmRevision, ContributedArchitecture, ContributedInstruction, ContributedName,
    ContributedProfile, ContributedStatus, CpuProfile, DecodeMode, DecodeRequest, Decoders,
    MachineBinding, MachineFormat, StaticTarget, TargetKind,
};
use crate::isa_images;
use crate::{
    Command, Document, Editor, Error, FileOffset, MemorySource, ReferenceListProgress, ViewMode,
};

const HEADER: usize = 0x10;
const BANK: usize = 0x1000;
const FIXED: usize = HEADER;
const SWITCHABLE: usize = HEADER + BANK;

/// A generated toy cartridge: a 16-byte header, a 4 KiB fixed bank for
/// F000-FFFF and two 4 KiB banks for the window at 8000.
fn cartridge() -> Vec<u8> {
    let mut bytes = vec![0xea; HEADER + 3 * BANK];
    bytes[..HEADER].fill(0);
    bytes[..4].copy_from_slice(b"BNK1");
    bytes[4] = 2;
    // F000: LDA #1; JSR 8000; JMP F005; F008: RTI.
    bytes[FIXED..FIXED + 9]
        .copy_from_slice(&[0xa9, 0x01, 0x20, 0x00, 0x80, 0x4c, 0x05, 0xf0, 0x40]);
    // FFFA: NMI F008, RESET F000, IRQ F008.
    bytes[FIXED + 0xffa..FIXED + BANK].copy_from_slice(&[0x08, 0xf0, 0x00, 0xf0, 0x08, 0xf0]);
    // Bank 0: LDX #0; RTS. Bank 1: LDY #1; NOP; RTS.
    bytes[SWITCHABLE..SWITCHABLE + 3].copy_from_slice(&[0xa2, 0x00, 0x60]);
    bytes[SWITCHABLE + BANK..SWITCHABLE + BANK + 4].copy_from_slice(&[0xa0, 0x01, 0xea, 0x60]);
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Behavior {
    Map,
    /// Two ranges overlap.
    Overlap,
    /// The plugin traps.
    Trap,
    /// The first bank has code of a CMOS processor, and the second one code of
    /// another decoder.
    NamesCpu,
}

/// The map that the example plugin `banked-map` describes, built in Rust.
struct Toy {
    spaces: Vec<ContributedAddressSpace>,
    behavior: Behavior,
    calls: Mutex<Vec<BankSelection>>,
}

fn name() -> ContributedName {
    ContributedName::parse_architecture("banked-map.cpu").unwrap()
}

impl Toy {
    fn new(behavior: Behavior) -> Arc<Self> {
        Arc::new(Self {
            spaces: vec![ContributedAddressSpace {
                name: name(),
                title: "Toy CPU".into(),
                address_bits: 16,
                // It also claims PE files, so that a test can show that a
                // built-in format keeps its own mapping.
                signatures: vec![
                    Signature {
                        offset: FileOffset::new(0),
                        bytes: b"BNK1".to_vec(),
                        any: 0,
                    },
                    Signature {
                        offset: FileOffset::new(0),
                        bytes: b"MZ".to_vec(),
                        any: 0,
                    },
                ],
                code: None,
                label: None,
            }],
            behavior,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<BankSelection> {
        self.calls.lock().unwrap().clone()
    }
}

fn range(start: u64, end: u64, slot: Option<usize>, file: Option<usize>) -> MapRange {
    MapRange {
        start,
        end,
        slot,
        file: file.map(|file| FileOffset::new(file as u64)),
        access: RangeAccess {
            read: true,
            execute: file.is_some(),
            write: file.is_none(),
        },
    }
}

impl AddressMaps for Toy {
    fn spaces(&self) -> &[ContributedAddressSpace] {
        &self.spaces
    }

    fn map(
        &self,
        request: &MapRequest<'_>,
        read: &mut DocumentReader<'_>,
    ) -> Result<AddressMap, String> {
        self.calls.lock().unwrap().push(*request.banks);
        if request.space.name != name() {
            return Ok(AddressMap::default());
        }
        if self.behavior == Behavior::Trap {
            return Err("module trapped".into());
        }
        let mut header = [0; HEADER];
        read(0, &mut header)?;
        let count = usize::from(header[4]);
        // No range, as the plugins answer for a file that they do not know,
        // or a fault.
        match count {
            0 => return Ok(AddressMap::default()),
            0xff => return Err("module trapped".into()),
            _ => {}
        }
        let bank = request.banks[0].map_or(0, usize::from).min(count - 1);
        let mut vectors = [0; 6];
        read((FIXED + 0xffa) as u64, &mut vectors)?;
        let vector = |at: usize| u64::from(u16::from_le_bytes([vectors[at], vectors[at + 1]]));
        let mut ranges = vec![
            range(0x0000, 0x07ff, None, None),
            range(0x8000, 0x8fff, Some(0), Some(SWITCHABLE + bank * BANK)),
            range(0xf000, 0xffff, None, Some(FIXED)),
        ];
        if self.behavior == Behavior::Overlap {
            ranges[0].end = 0x8000;
        }
        Ok(AddressMap {
            ranges,
            slots: vec![MapSlot {
                slot: 0,
                name: "Switchable".into(),
                banks: count,
            }],
            banks: (0..count)
                .map(|bank| MapBank {
                    slot: 0,
                    bank,
                    file: FileOffset::new((SWITCHABLE + bank * BANK) as u64),
                    length: BANK as u64,
                    name: format!("Bank {bank}"),
                })
                .collect(),
            mirrors: vec![MapMirror {
                start: 0xe000,
                end: 0xefff,
                of: 0xf000,
            }],
            vectors: vec![
                MapVector {
                    address: vector(0),
                    name: "NMI".into(),
                    entry: false,
                },
                MapVector {
                    address: vector(2),
                    name: "RESET".into(),
                    entry: true,
                },
                MapVector {
                    address: vector(4),
                    name: "IRQ".into(),
                    entry: false,
                },
            ],
            notes: Vec::new(),
            cpu: match (self.behavior, bank) {
                (Behavior::NamesCpu, 0) => MapCpu::Profile(profile("cmos")),
                (Behavior::NamesCpu, _) => MapCpu::Other,
                _ => MapCpu::Default,
            },
        })
    }
}

/// A profile of the toy decoder.
fn profile(id: &str) -> ContributedName {
    ContributedName::parse_profile(&format!("toy.6502.{id}")).unwrap()
}

/// The few 6502 instructions of the toy cartridge. With a second decoder, an odd
/// address has code of that one.
struct ToyCpu(Vec<ContributedArchitecture>);

fn cpu() -> DecodeMode {
    DecodeMode::Contributed(ContributedName::parse_architecture("toy.6502").unwrap())
}

impl ToyCpu {
    fn new() -> Arc<Self> {
        Arc::new(Self(vec![ContributedArchitecture {
            name: ContributedName::parse_architecture("toy.6502").unwrap(),
            title: "Toy 6502".into(),
            index: 0,
            longest: 3,
            alignment: 1,
            address_bits: 16,
            profiles: Vec::new(),
            version: 1,
            machines: Vec::new(),
            odd: Vec::new(),
            elf_code: None,
            bundle: None,
            context: None,
            config: None,
            unit: 1,
            pointer_unit: 1,
            even: None,
        }]))
    }
}

impl Decoders for ToyCpu {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.0
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let mut bytes = request.bytes;
        let mut instructions = Vec::new();
        while let (&[first, ..], true) = (bytes, instructions.len() < request.count) {
            let (name, length, kind) = match first {
                0x20 => ("JSR", 3, Some(TargetKind::Call)),
                0x4c => ("JMP", 3, Some(TargetKind::Jump)),
                0xa0 => ("LDY", 2, None),
                0xa2 => ("LDX", 2, None),
                0xa9 => ("LDA", 2, None),
                0x40 => ("RTI", 1, None),
                0x60 => ("RTS", 1, None),
                0xea => ("NOP", 1, None),
                _ => ("", 1, None),
            };
            let status = match name {
                "" => ContributedStatus::Unknown,
                _ if length > bytes.len() => ContributedStatus::Truncated,
                _ => ContributedStatus::Decoded,
            };
            let length = length.min(bytes.len());
            let (whole, rest) = bytes.split_at(length);
            let odd = u8::from(self.0.len() > 1);
            let targets = match (kind, whole) {
                (Some(kind), &[_, low, high]) => vec![StaticTarget {
                    kind,
                    address: VirtualAddress::new(u16::from_le_bytes([low & !odd, high]).into()),
                    odd: low & odd == 1,
                }],
                _ => Vec::new(),
            };
            instructions.push(ContributedInstruction {
                length,
                status,
                text: name.into(),
                operands: Vec::new(),
                targets,
                delay_slot: None,
            });
            bytes = rest;
        }
        Ok(instructions)
    }
}

fn editor_for(bytes: Vec<u8>, toy: &Arc<Toy>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.set_decoders(Some(ToyCpu::new()));
    editor.set_address_maps(Some(toy.clone()));
    editor.refresh_analysis();
    editor
}

fn editor(toy: &Arc<Toy>) -> Editor<MemorySource> {
    editor_for(cartridge(), toy)
}

fn goto(editor: &mut Editor<MemorySource>, address: u64) -> Result<FileOffset, Error> {
    editor.dispatch(Command::GotoDotted(address))?;
    Ok(editor.cursor())
}

fn address(editor: &Editor<MemorySource>) -> (u64, bool) {
    editor.view_address(editor.cursor())
}

fn message(error: Error) -> String {
    error.to_string()
}

#[test]
fn goto_entry_and_branches_resolve_through_the_map() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    let (space, map) = editor.address_map().unwrap();
    assert_eq!(space.name, name());
    assert_eq!(map.vectors.len(), 3);
    assert_eq!(editor.address_map_choice(), MapChoice::Auto);

    assert_eq!(
        goto(&mut editor, 0xf000).unwrap(),
        FileOffset::new(FIXED as u64)
    );
    assert_eq!(address(&editor), (0xf000, true));
    assert_eq!(
        goto(&mut editor, 0x8002).unwrap(),
        FileOffset::new(SWITCHABLE as u64 + 2)
    );
    // Unmapped addresses stay unavailable, each with its reason.
    for (target, expected) in [
        (
            0x4000,
            "address 4000 is not in the address map of Toy CPU (banked-map.cpu)",
        ),
        (
            0x0100,
            "address 100 has no file bytes in the address map of Toy CPU",
        ),
        (
            0x1_0000,
            "address 10000 does not fit the 16-bit addresses of Toy CPU",
        ),
    ] {
        let error = message(goto(&mut editor, target).unwrap_err());
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(editor.cursor(), FileOffset::new(SWITCHABLE as u64 + 2));

    // F5 Entry follows RESET and keeps the mode, as NES-01 decided.
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(FIXED as u64));
    assert_eq!(editor.mode(), ViewMode::Hex);

    // Code with the toy decoder: the header is data, the JSR has
    // a key and its target is in the selected bank.
    editor
        .dispatch(Command::SetDecodeMode(Some(cpu())))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    let rows = editor.code_rows(HEADER + 8).unwrap();
    assert!(
        rows[0]
            .instruction
            .text
            .ends_with("not in the address map of Toy CPU"),
        "{}",
        rows[0].instruction.text
    );
    assert!(!rows[0].mapped);
    let rows: Vec<_> = rows
        .into_iter()
        .skip_while(|row| row.offset.get() < FIXED as u64)
        .collect();
    assert_eq!(rows[0].instruction.address.get(), 0xf000);
    let jsr = rows
        .iter()
        .find(|row| row.instruction.text.starts_with("JSR"))
        .unwrap();
    assert_eq!(jsr.instruction.address.get(), 0xf002);
    let number = jsr.branch_number.unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(FIXED as u64)))
        .unwrap();
    let _ = editor.code_rows(8).unwrap();
    editor.dispatch(Command::FollowBranch(number)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(SWITCHABLE as u64));
    assert_eq!(address(&editor), (0x8000, true));
    let rows = editor.code_rows(2).unwrap();
    assert!(rows[0].instruction.text.starts_with("LDX"), "{rows:?}");
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(FIXED as u64));

    // The bank that no range shows is data with its reason.
    editor
        .dispatch(Command::Goto(FileOffset::new((SWITCHABLE + BANK) as u64)))
        .unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert!(
        rows[0]
            .instruction
            .text
            .ends_with("Switchable bank 1 is not selected"),
        "{}",
        rows[0].instruction.text
    );
    assert!(!editor.document().is_dirty());
    // One call served all of this.
    assert_eq!(toy.calls().len(), 1);
}

#[test]
fn bank_selection_moves_the_window_and_history_restores_it() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    editor
        .dispatch(Command::SetDecodeMode(Some(cpu())))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    goto(&mut editor, 0x8000).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(SWITCHABLE as u64));

    editor
        .dispatch(Command::SelectBank { slot: 0, bank: 1 })
        .unwrap();
    // The cursor keeps its address and now sees bank 1.
    assert_eq!(editor.cursor(), FileOffset::new((SWITCHABLE + BANK) as u64));
    assert_eq!(address(&editor), (0x8000, true));
    assert_eq!(editor.selected_bank(0), Some(1));
    assert_eq!(editor.address_map().unwrap().1.current_bank(0), Some(1));
    let rows = editor.code_rows(2).unwrap();
    assert!(rows[0].instruction.text.starts_with("LDY"), "{rows:?}");
    let mut expected = BankSelection::default();
    expected[0] = Some(1);
    assert_eq!(toy.calls().last(), Some(&expected));
    goto(&mut editor, 0x8001).unwrap();
    goto(&mut editor, 0xf000).unwrap();

    // Backspace returns to bank 1 at 8001, then to bank 0 at 8000.
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(
        editor.cursor(),
        FileOffset::new((SWITCHABLE + BANK) as u64 + 1)
    );
    assert_eq!(editor.selected_bank(0), Some(1));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new((SWITCHABLE + BANK) as u64));
    assert_eq!(editor.selected_bank(0), Some(1));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(SWITCHABLE as u64));
    assert_eq!(editor.selected_bank(0), None);
    assert_eq!(address(&editor), (0x8000, true));
    assert_eq!(editor.address_map().unwrap().1.current_bank(0), Some(0));
    // Bank 1 is hidden again.
    editor
        .dispatch(Command::Goto(FileOffset::new((SWITCHABLE + BANK) as u64)))
        .unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert!(
        rows[0]
            .instruction
            .text
            .ends_with("Switchable bank 1 is not selected")
    );

    for (slot, bank, expected) in [
        (0, 2, "slot 0 (Switchable) has banks 0 to 1"),
        (3, 0, "has no slot 3"),
    ] {
        let error = message(
            editor
                .dispatch(Command::SelectBank { slot, bank })
                .unwrap_err(),
        );
        assert!(error.contains(expected), "{error}");
    }
    assert!(!editor.document().is_dirty());
}

/// #1474: the list of extensions loads more of them and sets the maps again.
#[test]
fn the_banks_and_the_mirror_stay_while_the_same_map_applies() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    editor
        .dispatch(Command::SelectBank { slot: 0, bank: 1 })
        .unwrap();
    goto(&mut editor, 0xe004).unwrap();
    // The maps are set twice before the next refresh, as two extensions do.
    editor.set_address_maps(Some(toy.clone()));
    editor.set_address_maps(Some(toy.clone()));
    editor.refresh_analysis();
    assert_eq!(editor.selected_bank(0), Some(1));
    assert_eq!(address(&editor), (0xe004, true));
    assert_eq!(
        goto(&mut editor, 0x8000).unwrap(),
        FileOffset::new((SWITCHABLE + BANK) as u64)
    );

    // A map that is gone for a time starts from its first banks.
    editor.set_address_maps(None);
    editor.refresh_analysis();
    editor.set_address_maps(Some(toy));
    editor.refresh_analysis();
    assert_eq!(editor.selected_bank(0), None);
}

#[test]
fn a_mirror_keeps_its_own_addresses_in_history() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    assert_eq!(
        goto(&mut editor, 0xe004).unwrap(),
        FileOffset::new(FIXED as u64 + 4)
    );
    assert_eq!(address(&editor), (0xe004, true));
    assert_eq!(
        goto(&mut editor, 0xf004).unwrap(),
        FileOffset::new(FIXED as u64 + 4)
    );
    assert_eq!(address(&editor), (0xf004, true));
    // The same byte through the mirror is a separate place to return to.
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(FIXED as u64 + 4));
    assert_eq!(address(&editor), (0xe004, true));
    editor
        .dispatch(Command::SetDecodeMode(Some(cpu())))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0xe004);
}

#[test]
fn a_broken_map_is_dropped_with_its_reason() {
    for (behavior, expected) in [
        (
            Behavior::Overlap,
            "the map of banked-map stopped for this document: invalid address map: ranges must be sorted by address and must not overlap",
        ),
        (
            Behavior::Trap,
            "the map of banked-map stopped for this document: module trapped",
        ),
    ] {
        let toy = Toy::new(behavior);
        let bytes = cartridge();
        let mut editor = editor_for(bytes.clone(), &toy);
        assert!(editor.address_map().is_none());
        assert_eq!(editor.address_map_problem(), Some(expected));
        // Without the map the file is raw again, and a dot without a raw
        // base says why the map is gone.
        let error = message(goto(&mut editor, 0xf000).unwrap_err());
        assert!(error.contains(expected), "{error}");
        // A raw base is the user's own mapping and works as before.
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
            .unwrap();
        assert_eq!(goto(&mut editor, 0x1010).unwrap(), FileOffset::new(0x10));
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0)))
            .unwrap();
        // The plugin stays stopped for the document and is not called again.
        editor.refresh_analysis();
        editor.refresh_analysis();
        assert_eq!(toy.calls().len(), 1);
        assert_eq!(
            editor.view_control_unavailable(crate::ViewControl::AddressMap),
            Some("No extension address map applies to this document")
        );
        // Explicitly choosing it says why it does not apply.
        editor
            .dispatch(Command::SetAddressMap(MapChoice::Selected(name())))
            .unwrap();
        editor.refresh_analysis();
        assert_eq!(editor.address_map_problem(), Some(expected));
        let error = message(goto(&mut editor, 0xf000).unwrap_err());
        assert!(error.contains(expected), "{error}");
        assert_eq!(editor.document().len(), bytes.len() as u64);
        assert!(!editor.document().is_dirty());
        // Loading the plugin again clears the stop.
        let again = Toy::new(Behavior::Map);
        editor.set_address_maps(None);
        editor.set_address_maps(Some(again.clone()));
        editor.refresh_analysis();
        assert!(editor.address_map().is_some());
    }
}

#[test]
fn a_recognized_map_stays_while_the_recognized_bytes_are_edited() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    let write = |editor: &mut Editor<MemorySource>, offset, bytes: &[u8]| {
        editor
            .document_mut()
            .overwrite(FileOffset::new(offset), bytes)
            .unwrap();
        editor.refresh_analysis();
    };
    // The magic is gone, and the map of the file stays.
    write(&mut editor, 0, b"XXXX");
    assert!(editor.address_map().is_some());
    assert_eq!(
        goto(&mut editor, 0xf000).unwrap(),
        FileOffset::new(FIXED as u64)
    );
    assert_eq!(address(&editor), (0xf000, true));

    // An edit that leaves no map drops it without a fault of the plugin,
    // which is asked once, and undoing that edit alone brings it again.
    write(&mut editor, 4, &[0]);
    assert!(editor.address_map().is_none());
    assert_eq!(editor.address_map_problem(), None);
    let calls = toy.calls().len();
    editor.refresh_analysis();
    editor.refresh_analysis();
    assert_eq!(toy.calls().len(), calls);
    write(&mut editor, 4, &[2]);
    assert!(editor.address_map().is_some());

    // With the magic in its place the plugin still knows the file, so an address
    // gives the reason and is no file offset.
    write(&mut editor, 0, b"BNK1");
    write(&mut editor, 4, &[0]);
    assert!(editor.address_map().is_none());
    assert_eq!(editor.address_map_problem(), Some(NO_MAP));
    let cursor = editor.cursor();
    assert_eq!(goto(&mut editor, 0x2000).unwrap_err().to_string(), NO_MAP);
    assert_eq!(editor.cursor(), cursor);
    write(&mut editor, 4, &[2]);
    assert!(editor.address_map().is_some());
    assert_eq!(editor.address_map_problem(), None);

    // The automatic choice that the user makes again reads the edited file.
    write(&mut editor, 0, b"XXXX");
    for choice in [MapChoice::Off, MapChoice::Auto] {
        editor.dispatch(Command::SetAddressMap(choice)).unwrap();
        editor.refresh_analysis();
        assert!(editor.address_map().is_none(), "{choice:?}");
    }
}

/// Why a file that the plugin knows has no map.
const NO_MAP: &str = "the map of banked-map has no range for this file";

#[test]
fn a_file_without_a_map_gets_one_when_an_edit_repairs_it() {
    let mut damaged = cartridge();
    damaged[4] = 0;
    let write = |editor: &mut Editor<MemorySource>, byte| {
        editor
            .document_mut()
            .overwrite(FileOffset::new(4), &[byte])
            .unwrap();
        editor.refresh_analysis();
    };
    for choice in [MapChoice::Auto, MapChoice::Selected(name())] {
        let toy = Toy::new(Behavior::Map);
        let mut editor = editor_for(damaged.clone(), &toy);
        editor.dispatch(Command::SetAddressMap(choice)).unwrap();
        editor.refresh_analysis();
        assert!(editor.address_map().is_none());
        assert_eq!(editor.address_map_problem(), Some(NO_MAP), "{choice:?}");
        assert!(!editor.address_map_failed());
        assert_eq!(goto(&mut editor, 0xf000).unwrap_err().to_string(), NO_MAP);
        // The plugin is not asked again about the same bytes.
        let calls = toy.calls().len();
        editor.refresh_analysis();
        assert_eq!(toy.calls().len(), calls);

        write(&mut editor, 2);
        assert!(editor.address_map().is_some(), "{choice:?}");
        assert_eq!(
            goto(&mut editor, 0xf000).unwrap(),
            FileOffset::new(FIXED as u64)
        );
        write(&mut editor, 0);
        assert!(editor.address_map().is_none());
        assert_eq!(editor.address_map_problem(), Some(NO_MAP));
        write(&mut editor, 2);
        assert!(editor.address_map().is_some(), "{choice:?}");
    }
}

#[test]
fn a_plugin_without_a_map_leaves_the_file_to_another_one() {
    let toy = Toy::new(Behavior::Map);
    let mut other = toy.spaces[0].clone();
    other.name = ContributedName::parse_architecture("other.cpu").unwrap();
    let toy = Arc::new(Toy {
        spaces: vec![other, toy.spaces[0].clone()],
        behavior: Behavior::Map,
        calls: Mutex::new(Vec::new()),
    });
    let mut editor = editor_for(cartridge(), &toy);
    let (space, _) = editor.address_map().unwrap();
    assert_eq!(space.name, name());
    assert_eq!(editor.address_map_problem(), None);
    assert_eq!(toy.calls().len(), 2);
    editor.refresh_analysis();
    assert_eq!(toy.calls().len(), 2);
}

#[test]
fn a_fault_of_a_kept_map_stops_the_plugin_with_its_reason() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    for (offset, bytes) in [(0, &b"XXXX"[..]), (4, &[0xff][..])] {
        editor
            .document_mut()
            .overwrite(FileOffset::new(offset), bytes)
            .unwrap();
        editor.refresh_analysis();
    }
    assert!(editor.address_map().is_none());
    assert_eq!(
        editor.address_map_problem(),
        Some("the map of banked-map stopped for this document: module trapped")
    );
}

#[test]
fn a_return_to_the_automatic_choice_keeps_the_map_through_edits() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    goto(&mut editor, 0xf000).unwrap();
    goto(&mut editor, 0xf008).unwrap();
    editor
        .dispatch(Command::SetAddressMap(MapChoice::Selected(name())))
        .unwrap();
    editor.refresh_analysis();
    // The history entry brings the automatic choice back.
    editor.dispatch(Command::ReturnNavigation).unwrap();
    editor.refresh_analysis();
    assert_eq!(editor.address_map_choice(), MapChoice::Auto);
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"XXXX")
        .unwrap();
    editor.refresh_analysis();
    assert!(editor.address_map().is_some());
}

#[test]
fn the_view_of_a_kept_map_stays_only_while_that_map_applies() {
    let toy = Toy::new(Behavior::Map);
    let mut editor = editor(&toy);
    let Ok(ViewChoice::Selected(plugin)) = "banked-map".parse() else {
        panic!("a plugin id");
    };
    editor.set_format_views(vec![ContributedFormatView {
        plugin,
        title: "Toy".into(),
        signatures: vec![Signature {
            offset: FileOffset::new(0),
            bytes: b"BNK1".to_vec(),
            any: 0,
        }],
    }]);
    let write = |editor: &mut Editor<MemorySource>, offset, bytes: &[u8]| {
        editor
            .document_mut()
            .overwrite(FileOffset::new(offset), bytes)
            .unwrap();
        editor.refresh_analysis();
    };
    assert!(editor.format_view().unwrap().is_some());
    write(&mut editor, 0, b"XXXX");
    assert!(editor.format_view().unwrap().is_some());
    // The map stops: its view does not stay without it.
    write(&mut editor, 4, &[0xff]);
    assert!(editor.address_map().is_none());
    assert_eq!(editor.format_view(), Ok(None));
}

#[test]
fn built_in_formats_and_raw_settings_keep_their_mapping_until_a_map_is_chosen() {
    let toy = Toy::new(Behavior::Map);
    // PE is a built-in format: the automatic choice leaves it alone even
    // though the toy plugin is loaded and claims its magic.
    let mut image = editor_for(crate::symbol_fixtures::pe64(), &toy);
    assert!(image.address_map().is_none());
    let entry = image.executable().unwrap().entry.unwrap();
    let start = goto(&mut image, entry.get()).unwrap();
    assert_eq!(address(&image), (entry.get(), true));
    assert_ne!(start.get(), entry.get());
    assert!(toy.calls().is_empty());

    let mut editor = editor(&toy);
    assert!(editor.address_map().is_some());
    // A raw base is the user's own mapping and turns the automatic map off.
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor.refresh_analysis();
    assert!(editor.address_map().is_none());
    assert_eq!(goto(&mut editor, 0x1010).unwrap(), FileOffset::new(0x10));
    // An explicit choice wins over the raw base.
    editor
        .dispatch(Command::SetAddressMap(MapChoice::Selected(name())))
        .unwrap();
    assert_eq!(
        goto(&mut editor, 0xf000).unwrap(),
        FileOffset::new(FIXED as u64)
    );
    assert!(editor.address_map().is_some());
    editor
        .dispatch(Command::SetAddressMap(MapChoice::Off))
        .unwrap();
    editor.refresh_analysis();
    assert!(editor.address_map().is_none());
    assert_eq!(goto(&mut editor, 0x1010).unwrap(), FileOffset::new(0x10));
    let error = message(
        editor
            .dispatch(Command::SetAddressMap(MapChoice::Selected(
                ContributedName::parse_architecture("other.cpu").unwrap(),
            )))
            .unwrap_err(),
    );
    assert!(
        error.contains("No loaded extension maps other.cpu"),
        "{error}"
    );
}

/// A cartridge whose map names the processor `cmos` in bank 0 and another decoder in
/// bank 1. The toy decoder has the processors `nmos` and `cmos`.
fn toy_with_processors() -> (Arc<Toy>, Arc<ToyCpu>) {
    let mut toy = Toy::new(Behavior::NamesCpu);
    let spaces = &mut Arc::get_mut(&mut toy).unwrap().spaces;
    spaces[0].code = Some(MapCode::contributed(architecture("toy.6502")));
    let mut processor = ToyCpu::new();
    let architectures = &mut Arc::get_mut(&mut processor).unwrap().0;
    architectures[0].profiles = ["nmos", "cmos"]
        .map(|id| ContributedProfile {
            name: profile(id),
            title: id.to_uppercase(),
        })
        .to_vec();
    (toy, processor)
}

fn architecture(name: &str) -> ContributedName {
    ContributedName::parse_architecture(name).unwrap()
}

#[test]
fn a_map_names_the_processor_of_its_decoder() {
    let decoder = architecture("toy.6502");
    let cmos = CpuProfile::Contributed(profile("cmos"));
    let nmos = CpuProfile::Contributed(profile("nmos"));
    let (toy, mut processor) = toy_with_processors();
    let architectures = &mut Arc::get_mut(&mut processor).unwrap().0;
    let other = ContributedArchitecture {
        name: architecture("other.cpu"),
        index: 1,
        ..architectures[0].clone()
    };
    architectures.push(other);
    let mut editor = editor(&toy);
    editor.set_decoders(Some(processor));
    editor.refresh_analysis();
    let state = |editor: &Editor<MemorySource>| {
        let context = editor.decode_context();
        let named = editor.header_profile(decoder);
        (context.mode, context.cpu, named.map(|named| named.name))
    };
    // The first bank has the processor that the map names.
    let first = (Some(cpu()), Some(cmos), Some(profile("cmos")));
    assert_eq!(state(&editor), first);
    assert_eq!(editor.cpu_profile_override(), None);
    // The user can choose another one, and give it up again.
    editor.dispatch(Command::SetCpuProfile(Some(nmos))).unwrap();
    assert_eq!(state(&editor).1, Some(nmos));
    editor.dispatch(Command::SetCpuProfile(None)).unwrap();
    assert_eq!(state(&editor), first);
    // Another decoder does not get it.
    let mode = Some(DecodeMode::Contributed(architecture("other.cpu")));
    editor.dispatch(Command::SetDecodeMode(mode)).unwrap();
    assert_eq!(state(&editor), (mode, None, Some(profile("cmos"))));
    editor.dispatch(Command::SetDecodeMode(None)).unwrap();
    assert_eq!(state(&editor), first);
    // The second bank has code of another decoder, so the file is raw code
    // for the automatic choice. Its addresses stay those of the map.
    editor
        .dispatch(Command::SelectBank { slot: 0, bank: 1 })
        .unwrap();
    editor.refresh_analysis();
    let (mode, chosen, named) = state(&editor);
    assert_ne!(mode, Some(cpu()));
    assert_eq!((chosen, named), (None, None));
    goto(&mut editor, 0x8000).unwrap();
    assert_eq!(address(&editor), (0x8000, true));
    // The decoder of the map is still there by name, without a processor.
    editor
        .dispatch(Command::SetDecodeMode(Some(cpu())))
        .unwrap();
    assert_eq!(state(&editor), (Some(cpu()), None, None));
}

#[test]
fn a_map_names_a_decoder_of_the_editor_and_its_version_of_arm() {
    let mut toy = Toy::new(Behavior::Map);
    let spaces = &mut Arc::get_mut(&mut toy).unwrap().spaces;
    spaces[0].code = Some(MapCode::parse_built_in("arm:armv4t").unwrap());
    let mut editor = editor(&toy);
    let state = |editor: &Editor<MemorySource>| {
        let context = editor.decode_context();
        (context.mode, context.arm_revision)
    };
    let (arm, thumb) = (Some(DecodeMode::Arm), Some(DecodeMode::Thumb));
    let (v4, v7) = (Some(ArmRevision::V4T), Some(ArmRevision::V7));
    assert_eq!(state(&editor), (arm, v4));
    assert_eq!(editor.arm_revision_override(), None);
    // The other state has the same version, and the user can choose another one.
    for (command, expected) in [
        (Command::SetDecodeMode(thumb), (thumb, v4)),
        (Command::SetArmRevision(v7), (thumb, v7)),
        (Command::SetDecodeMode(None), (arm, v7)),
        (Command::SetArmRevision(None), (arm, v4)),
        (
            Command::SetDecodeMode(Some(DecodeMode::X86_32)),
            (Some(DecodeMode::X86_32), None),
        ),
        (Command::SetDecodeMode(thumb), (thumb, v4)),
        // Without the map the file says nothing about the version.
        (Command::SetAddressMap(MapChoice::Off), (thumb, None)),
    ] {
        editor.dispatch(command.clone()).unwrap();
        editor.refresh_analysis();
        assert_eq!(state(&editor), expected, "{command:?}");
    }
}

#[test]
fn the_processor_of_a_chosen_map_comes_before_the_one_of_the_header() {
    const MACHINE: u16 = 60_000;
    let (toy, mut processor) = toy_with_processors();
    Arc::get_mut(&mut processor).unwrap().0[0].machines = vec![MachineBinding {
        format: MachineFormat::Elf,
        machine: MACHINE.into(),
        profile: Some(0),
    }];
    let header = isa_images::Header {
        machine: MACHINE,
        wide: false,
        big: false,
        flags: 0,
    };
    let mut editor = editor_for(isa_images::elf(header, &[0xea; 4 * BANK]), &toy);
    editor.set_decoders(Some(processor));
    editor.refresh_analysis();
    let processor = |editor: &Editor<MemorySource>| editor.decode_context().cpu;
    let named = |id| Some(CpuProfile::Contributed(profile(id)));
    assert!(editor.address_map().is_none());
    assert_eq!(processor(&editor), named("nmos"));
    editor
        .dispatch(Command::SetAddressMap(MapChoice::Selected(name())))
        .unwrap();
    editor.refresh_analysis();
    assert!(editor.address_map().is_some());
    assert_eq!(processor(&editor), named("cmos"));
}

#[test]
fn a_bank_of_another_decoder_ends_the_instruction_mode_of_a_branch() {
    let (toy, mut processor) = toy_with_processors();
    let architectures = &mut Arc::get_mut(&mut processor).unwrap().0;
    let compact = ContributedArchitecture {
        name: architecture("toy.compact"),
        index: 1,
        even: Some(architecture("toy.6502")),
        ..architectures[0].clone()
    };
    architectures[0].odd = vec![compact.name];
    architectures.push(compact);
    // 8000: JSR 8005, whose bit 0 selects the other decoder.
    let mut bytes = cartridge();
    bytes[SWITCHABLE..SWITCHABLE + 3].copy_from_slice(&[0x20, 0x05, 0x80]);
    let mut editor = editor_for(bytes, &toy);
    editor.set_decoders(Some(processor));
    editor.refresh_analysis();
    goto(&mut editor, 0x8000).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let _ = editor.code_rows(1).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(address(&editor), (0x8004, true));
    let compact = Some(DecodeMode::Contributed(architecture("toy.compact")));
    assert_eq!(editor.decode_context().mode, compact);
    // The code of bank 1 is for another decoder.
    editor
        .dispatch(Command::SelectBank { slot: 0, bank: 1 })
        .unwrap();
    let mode = editor.decode_context().mode;
    assert!(mode != compact && mode != Some(cpu()), "{mode:?}");
    // The way back has the bank and the mode again.
    editor.dispatch(Command::ReturnNavigation).unwrap();
    editor.refresh_analysis();
    assert_eq!(address(&editor), (0x8004, true));
    assert_eq!(editor.decode_context().mode, compact);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    editor.refresh_analysis();
    assert_eq!(address(&editor), (0x8000, true));
    assert_eq!(editor.decode_context().mode, Some(cpu()));
}

#[test]
fn a_reference_scan_uses_the_addresses_of_the_map() {
    let toy = Toy::new(Behavior::Map);
    let mut bytes = cartridge();
    // x86-16 code: E8 rel16 is CALL. F010: CALL 8010, and bank 0 has CALL
    // 8010 at 8000, bank 1 at 8020. The header has the bytes of a call too.
    let call = |at: u16, target: u16| {
        let [low, high] = target.wrapping_sub(at.wrapping_add(3)).to_le_bytes();
        [0xe8, low, high]
    };
    bytes.fill(0x90);
    bytes[..5].copy_from_slice(b"BNK1\x02");
    bytes[8..11].copy_from_slice(&call(8, 0x8010));
    bytes[FIXED + 0x10..][..3].copy_from_slice(&call(0xf010, 0x8010));
    bytes[SWITCHABLE..][..3].copy_from_slice(&call(0x8000, 0x8010));
    bytes[SWITCHABLE + BANK + 0x20..][..3].copy_from_slice(&call(0x8020, 0x8010));
    let mut editor = editor_for(bytes, &toy);
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    for (bank, expected) in [
        (0, [FIXED + 0x10, SWITCHABLE]),
        (1, [FIXED + 0x10, SWITCHABLE + BANK + 0x20]),
    ] {
        editor
            .dispatch(Command::SelectBank { slot: 0, bank })
            .unwrap();
        goto(&mut editor, 0x8010).unwrap();
        for budget in [1, 4096] {
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: None,
                })
                .unwrap();
            while editor.step_reference_list(budget).unwrap() == ReferenceListProgress::Scanning {}
            let list = editor.reference_list().unwrap();
            assert_eq!(list.progress(), ReferenceListProgress::Complete);
            assert_eq!(
                list.hits()
                    .iter()
                    .map(|hit| hit.source.offset.get() as usize)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}
