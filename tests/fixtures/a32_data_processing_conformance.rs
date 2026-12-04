//! Original A32 vectors checked against Arm DDI 0406C.d and LLVM MC 23.1.6.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, ArmRevision, DecodeMode, DecodeStatus, decode_one,
};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ViewMode,
};

const BASE: u64 = 0x1000;
const A32: DecodeMode = DecodeMode::Arm;

fn storage(word: u32, endian: Endian) -> [u8; 4] {
    match endian {
        Endian::Little => word.to_le_bytes(),
        Endian::Big => word.to_be_bytes(),
    }
}

fn editor(
    bytes: Vec<u8>,
    base: u64,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    for command in [
        Command::SetRaw(true),
        Command::SetRawBase(VirtualAddress::new(base)),
        Command::SetDecodeMode(Some(A32)),
        Command::SetEndian(Some(endian)),
        Command::SetArmRevision(revision),
        Command::SetMode(ViewMode::Code),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor
}

pub fn check_operands() -> usize {
    let mnemonics = [
        "and", "eor", "sub", "rsb", "add", "adc", "sbc", "rsc", "tst", "teq", "cmp", "cmn", "orr",
        "mov", "bic", "mvn",
    ];
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let address = VirtualAddress::new(BASE);
        for (opcode, mnemonic) in mnemonics.into_iter().enumerate() {
            let comparison = (8..=11).contains(&opcode);
            let unary = matches!(opcode, 13 | 15);
            let fields = (opcode as u32) << 21
                | u32::from(comparison) << 20
                | u32::from(!unary) << 16
                | u32::from(!comparison) << 12;
            for (form, bits) in [(0, 0x0200_0112), (1, 0x42), (2, 0x312)] {
                let word = 0xe000_0000 | fields | bits;
                let bytes = storage(word, endian);
                let row = decode_one(&bytes, address, A32, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x} {row:?}");
                assert!(
                    row.text.starts_with(mnemonic) || opcode == 13 && row.text.starts_with("lsl"),
                    "{word:08x} {row:?}"
                );
                assert_eq!(row.bytes(), bytes);
                assert!(row.direct_branch.is_none());
                cases += 1;

                let invalid = if comparison {
                    Some(word | 0x2000)
                } else if unary {
                    Some(word | 0x20000)
                } else {
                    None
                };
                if let Some(word) = invalid {
                    let bytes = storage(word, endian);
                    let row = decode_one(&bytes, address, A32, endian).unwrap();
                    assert_eq!(
                        row.status,
                        DecodeStatus::InvalidEncoding,
                        "{word:08x} {row:?}"
                    );
                    assert_eq!(row.bytes(), bytes);
                    assert!(row.direct_branch.is_none() && row.address_operand.is_none());
                    cases += 1;
                }
                if form == 2 {
                    let pc_fields = [0x0f, 0x0f00, 0x0f000, 0x0f0000];
                    for bad in pc_fields.into_iter().take(if unary { 3 } else { 4 }) {
                        // Test/compare has a fixed-zero Rd rather than a PC operand.
                        let word = word | bad;
                        let bytes = storage(word, endian);
                        let row = decode_one(&bytes, address, A32, endian).unwrap();
                        assert_eq!(
                            row.status,
                            DecodeStatus::InvalidEncoding,
                            "{word:08x} {row:?}"
                        );
                        assert_eq!(row.bytes(), bytes);
                        assert!(row.direct_branch.is_none() && row.address_operand.is_none());
                        cases += 1;
                    }
                }
            }
        }
        for (word, text, target) in [
            (0xe28f_0004, "adr r0, 0x100c", Some(0x100c)),
            (0xe24f_0004, "adr r0, 0x1004", Some(0x1004)),
            (0xe24f_0000, "sub r0, pc, 0x0", Some(0x1008)),
            (0x129f_0004, "addsne r0, pc, 0x4", None),
            (0xe25f_f004, "subs pc, pc, 0x4", None),
        ] {
            let bytes = storage(word, endian);
            for cut in 1..4 {
                let row = decode_one(&bytes[..cut], address, A32, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::Truncated);
                assert_eq!(row.bytes(), &bytes[..cut]);
                cases += 1;
            }
            for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                let mut editor = editor(bytes.to_vec(), BASE, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let row = &rows[0].instruction;
                assert_eq!(row.text, text, "{word:08x} {revision:?}");
                assert_eq!(row.status, DecodeStatus::Decoded);
                assert_eq!(
                    row.address_operand,
                    target.map(|va| AddressOperand::Literal(VirtualAddress::new(va)))
                );
                assert!(row.direct_branch.is_none());
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_pc_writes() -> usize {
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
            let legacy = revision.is_some();
            for (word, expected) in [
                (0x128f_f008, Some(0x1010)), // ADDNE PC, PC, #8
                (0xe24f_f004, Some(0x1004)), // SUB PC, PC, #4
                (0xe1a0_f00f, Some(0x1008)), // MOV PC, PC
                (0xe1a0_f02f, Some(0)),      // LSR PC, PC, #32
                (0xe00f_f00f, Some(0x1008)), // AND PC, PC, PC
                (0xe22f_f008, Some(0x1000)), // EOR PC, PC, #8
                (0xe3a0_f012, legacy.then_some(0x10)),
                (0xe28f_f009, legacy.then_some(0x1010)),
                (0xe2af_f008, None), // ADC depends on carry.
                (0xe1a0_f06f, None), // RRX depends on carry.
                (0xe29f_f000, None), // Exception return depends on saved state.
                (0xe081_f002, None), // ADD PC reading two unknown registers.
            ] {
                let bytes = storage(word, endian);
                let mut editor = editor(bytes.to_vec(), BASE, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let row = &rows[0].instruction;
                assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x} {revision:?}");
                assert_eq!(row.bytes(), bytes);
                assert_eq!(
                    row.direct_branch
                        .map(|branch| (branch.address.get(), branch.mode)),
                    expected.map(|address| (address, A32)),
                    "{word:08x} {revision:?}"
                );
                assert!(row.address_operand.is_none());
                cases += 1;
            }
        }

        let address = VirtualAddress::new(0xffff_fffc);
        let source = storage(0xe28f_f000, endian);
        let row = decode_one(&source, address, A32, endian).unwrap();
        assert_eq!(row.direct_branch.unwrap().address.get(), 4);
        let row = decode_one(&source, VirtualAddress::new(0xffff_fffe), A32, endian).unwrap();
        assert_eq!(row.status, DecodeStatus::Unsupported);
        assert!(row.direct_branch.is_none());
        let row = decode_one(&source, VirtualAddress::new(0x1002), A32, endian).unwrap();
        assert!(row.direct_branch.is_none());
        cases += 3;

        let mut words = [0xe1a0_0000; 9];
        words[0] = 0xe081_f312; // Invalid register-shifted PC write.
        words[1] = 0xe28f_f014; // PC at 0x100c, branch to 0x1020.
        words[2] = 0xe29f_f010; // Unresolved exception return.
        words[7] = 0xe24f_f004; // PC at 0x1024, branch to 0x1020.
        words[8] = 0xe12f_ff1e; // BX LR.
        let bytes = words
            .into_iter()
            .flat_map(|word| storage(word, endian))
            .collect();
        let mut editor = editor(bytes, BASE, endian, Some(ArmRevision::V6));
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[0].branch_number, None);
        assert_eq!(rows[1].offset, FileOffset::new(4));
        assert_eq!(rows[1].branch_number, Some(1));
        assert_eq!(rows[2].branch_number, None);
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x20));
        assert_eq!(editor.decode_context().mode, Some(A32));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0));
        editor
            .dispatch(Command::Goto(FileOffset::new(0x20)))
            .unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(false),
            })
            .unwrap();
        let progress = (0..32)
            .map(|_| editor.step_reference_list(64).unwrap())
            .find(|progress| *progress != ReferenceListProgress::Scanning);
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 2);
        for (hit, from) in hits.iter().zip([4_u64, 28]) {
            assert_eq!(hit.source.offset, FileOffset::new(from));
            assert_eq!(hit.kind, ReferenceKind::Branch);
            assert_eq!(hit.bytes(), storage(words[from as usize / 4], endian));
        }
        editor.dispatch(Command::FollowReferenceHit(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(28));
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x20));
        cases += 2;

        let mut bytes = storage(0xe28f_f009, endian).to_vec();
        bytes.resize(0x18, 0);
        let mut editor = self::editor(bytes, BASE, endian, None);
        let history = editor.navigation_order();
        let problem = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(
            problem.to_string().contains("processor revision"),
            "{problem}"
        );
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.navigation_order(), history);
        editor
            .dispatch(Command::SetArmRevision(Some(ArmRevision::V6)))
            .unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x10));
        assert_eq!(editor.decode_context().mode, Some(A32));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0));
        cases += 1;
    }
    cases
}
