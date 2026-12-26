//! Run shared-core decoder checks in native Cargo tests and WASM replay.

use hiewbie_core::{
    BookmarkViewport, Command, Document, Editor, Effect, FileOffset, MemorySource, ReferenceKind,
    ReferenceListProgress, SearchProgress, ViewMode,
    formats::{Endian, VirtualAddress},
    instructions::{BranchTarget, DecodeMode, DecodeStatus, DecodedInstruction, decode_one},
};

fn decode(bytes: &[u8], mode: DecodeMode, address: u64) -> DecodedInstruction {
    decode_one(bytes, VirtualAddress::new(address), mode, Endian::Little).unwrap()
}

pub fn check_portable_corpus() -> usize {
    let mut cases = 0;
    for corpus in [
        include_str!("x86-decode-8.63.tsv"),
        include_str!("x86-16-hiew-8.63.tsv"),
        include_str!("x86-32-64-hiew-8.63.tsv"),
    ] {
        for row in corpus
            .lines()
            .filter(|row| !row.is_empty() && !row.starts_with('#'))
        {
            let fields: Vec<_> = row.split('\t').collect();
            let (bits, offset, hex, expected) = match fields.as_slice() {
                [bits, offset, _, hex, expected, _] => (*bits, *offset, *hex, *expected),
                [_, offset, _, hex, _, expected, _, _] => ("16", *offset, *hex, *expected),
                [bits, _, offset, _, hex, _, expected, _, _] => (*bits, *offset, *hex, *expected),
                _ => panic!("malformed fixture row: {row}"),
            };
            // HIEW-only boundary probes have no portable mnemonic oracle.
            if expected == "-" {
                continue;
            }
            let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
            let address = u64::from_str_radix(offset, 16).unwrap();
            let bytes: Vec<_> = (0..hex.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
                .collect();
            let decoded = decode(&bytes, mode, address);
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
            assert_eq!(decoded.bytes(), bytes, "{row}");
            assert_eq!(decoded.text, expected, "{row}");
            assert_eq!(decoded.direct_branch, None, "{row}");
            cases += 1;

            if bytes.len() > 1 {
                let tail = decode(&bytes[..bytes.len() - 1], mode, address);
                assert_eq!(tail.status, DecodeStatus::Truncated, "{row}");
                assert_eq!(tail.bytes(), &bytes[..1], "{row}");
                assert_eq!(tail.direct_branch, None, "{row}");
                cases += 1;
            }
        }
    }
    cases + check_extension_profile_neighbors()
}

pub fn check_x86_decode_invalidation() -> usize {
    let mut cases = 0;
    for hiew in [false, true] {
        let mut bytes = vec![0x90; 32];
        bytes[..7].copy_from_slice(&[0xb8, 0xeb, 4, 0x90, 0x90, 0xeb, 3]);
        bytes[11..16].copy_from_slice(&[0xe9, 3, 0, 0, 0]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        if hiew {
            editor = editor.with_hiew_x86_decode();
        }
        let source = FileOffset::new(1);
        for command in [
            Command::SetDecodeMode(Some(DecodeMode::X86_32)),
            Command::SetRawBase(VirtualAddress::new(0x1000)),
            Command::SetMode(ViewMode::Code),
            Command::Goto(source),
        ] {
            editor.dispatch(command).unwrap();
        }
        let rows = editor.code_viewport(FileOffset::new(0), 2).unwrap();
        // The unaligned JMP at offset 1 is inside the MOV immediate.
        assert_eq!(rows[0].instruction.bytes(), [0xb8, 0xeb, 4, 0x90, 0x90]);
        assert_eq!(rows[0].branch_number, None);
        assert_eq!(rows[1].offset.get(), 5);
        assert_eq!(rows[1].branch_number, Some(1));
        assert_eq!(rows[1].branch_target().unwrap().address.get(), 0x100a);
        editor.dispatch(Command::ResyncCode).unwrap();
        let origin = BookmarkViewport {
            top: source,
            column: 0,
        };
        editor.set_navigation_viewport(origin);
        // Follow immediately so a repaint cannot clear the old label for us.
        assert_eq!(
            editor.dispatch(Command::FollowBranch(1)).unwrap(),
            if hiew {
                Effect::PositionViewport(FileOffset::new(7))
            } else {
                Effect::None
            }
        );
        assert_eq!(editor.cursor().get(), 7);
        assert_eq!(
            editor.dispatch(Command::ReturnBranch).unwrap(),
            if hiew {
                Effect::RestoreNavigation(origin)
            } else {
                Effect::None
            }
        );
        assert_eq!(editor.cursor(), source);
        cases += 1;

        editor.dispatch(Command::BeginEdit).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        editor.dispatch(Command::WriteByte(5)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let rewritten = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(rewritten.bytes(), [0xeb, 5]);
        assert_eq!(rewritten.direct_branch.unwrap().address.get(), 0x1008);
        assert!(editor.document().is_dirty());
        editor.dispatch(Command::Undo).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let restored = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(restored.bytes(), [0xeb, 4]);
        assert_eq!(restored.direct_branch.unwrap().address.get(), 0x1007);
        assert!(!editor.document().is_dirty());
        editor.dispatch(Command::WriteByte(0xb8)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let longer = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(longer.bytes(), [0xb8, 4, 0x90, 0x90, 0xeb]);
        assert!(longer.direct_branch.is_none());
        editor.dispatch(Command::Undo).unwrap();
        assert_eq!(
            editor.code_rows(1).unwrap()[0].instruction.bytes(),
            [0xeb, 4]
        );
        assert!(!editor.document().is_dirty());
        editor.dispatch(Command::DiscardEdit).unwrap();
        cases += 4;

        editor.dispatch(Command::Goto(FileOffset::new(7))).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::NotFound)
        );
        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(source))
        );
        assert_eq!(editor.reference_hit().unwrap().destination.get(), 0x1007);
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0x2000)))
            .unwrap();
        assert!(editor.reference_hit().is_none());
        assert!(editor.dispatch(Command::NextReference).is_err());
        assert_eq!(editor.cursor(), source);
        let rebased = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(rebased.address.get(), 0x2001);
        assert_eq!(rebased.direct_branch.unwrap().address.get(), 0x2007);
        cases += 2;

        for (mode, len, destination) in [
            (DecodeMode::X86_16, 3, 0x2011),
            (DecodeMode::X86_32, 5, 0x2013),
            (DecodeMode::X86_64, 5, 0x2013),
        ] {
            editor.dispatch(Command::Goto(FileOffset::new(11))).unwrap();
            editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
            let rows = editor.code_viewport(FileOffset::new(11), 1).unwrap();
            assert_eq!(rows[0].instruction.bytes().len(), len);
            assert_eq!(rows[0].branch_target().unwrap().address.get(), destination);
            if hiew {
                let viewport = BookmarkViewport {
                    top: FileOffset::new(11),
                    column: 0,
                };
                let target = FileOffset::new(destination - 0x2000);
                let selected = FileOffset::new(12);
                editor.dispatch(Command::Goto(selected)).unwrap();
                editor.set_navigation_viewport(viewport);
                assert_eq!(
                    editor.dispatch(Command::FollowBranch(1)).unwrap(),
                    Effect::PositionViewport(target)
                );
                assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
                assert_eq!(editor.cursor(), target);
                assert_eq!(
                    editor.dispatch(Command::ReturnBranch).unwrap(),
                    Effect::RestoreNavigation(viewport)
                );
                assert_eq!(editor.cursor(), selected);
                editor.dispatch(Command::Goto(viewport.top)).unwrap();
                editor.code_viewport(viewport.top, 1).unwrap();
                cases += 1;
            }
            cases += 1;
        }
        editor.dispatch(Command::MoveCode(1)).unwrap();
        assert_eq!(editor.cursor().get(), 16);
        editor.dispatch(Command::ResyncCode).unwrap();
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor().get(), 15);
        cases += 1;
    }
    cases
}

pub fn check_hiew_x87_boundaries() -> usize {
    let cases = check_hiew_boundaries(&[
        include_str!("x87-wait-hiew-8.63.tsv"),
        include_str!("x87-opcodes-hiew-8.63.tsv"),
    ]);

    let legacy = decode(&[0xdb, 0xe4], DecodeMode::X86_16, 0);
    assert_eq!(legacy.status, DecodeStatus::Decoded);
    assert_eq!(legacy.bytes(), &[0xdb, 0xe4]);
    assert_eq!(legacy.text, "fnsetpm");
    cases + 1
}

pub fn check_hiew_system_boundaries() -> usize {
    let cases = check_hiew_boundaries(&[include_str!("x86-system-hiew-8.63.tsv")]);

    let bytes = [0x66, 0x0f, 0xae, 0xf0];
    let portable = decode(&bytes, DecodeMode::X86_64, 0);
    assert_eq!(portable.status, DecodeStatus::Decoded);
    assert_eq!(portable.bytes(), &bytes);
    assert_eq!(portable.text, "tpause eax");
    cases + 1
}

pub fn check_hiew_invalidation_boundaries(pe64: fn() -> Vec<u8>) -> usize {
    let mut cases = check_hiew_boundaries(&[include_str!("x86-invalidation-hiew-8.63.tsv")]);

    for (operation, name) in [(0x80, "invept"), (0x81, "invvpid"), (0x82, "invpcid")] {
        let bytes = [0x66, 0x0f, 0x38, operation, 0x05, 0x10, 0, 0, 0];
        let mode = DecodeMode::X86_64;
        let portable = decode(&bytes, mode, 0);
        assert_eq!(portable.status, DecodeStatus::Decoded);
        assert_eq!(portable.text, format!("{name} rax,[0x19]"));
        assert_eq!(portable.bytes(), bytes);
        assert_eq!(portable.address_operand.unwrap().address().get(), 0x19);
        assert!(portable.direct_branch.is_none());
        for width in 1..bytes.len() {
            assert_eq!(
                decode(&bytes[..width], mode, 0).status,
                DecodeStatus::Truncated
            );
            cases += 1;
        }
        let source = FileOffset::new(0x200);
        let target = FileOffset::new(0x219);
        let mut image = pe64();
        image[0x108..0x118].fill(0);
        image[0x200..].fill(0x90);
        image[0x200..0x209].copy_from_slice(&bytes);
        let mut editor =
            Editor::new(Document::new(MemorySource::new(image)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let rows = editor.code_rows(1).unwrap();
        if operation == 0x82 {
            assert_eq!(rows[0].instruction.bytes(), &bytes[..4]);
            assert!(rows[0].operand.is_none());
        } else {
            assert_eq!(rows[0].instruction.bytes(), bytes);
            assert_eq!(rows[0].operand.unwrap().address().get(), 0x1_4000_1019);
        }
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        let progress = (0..32)
            .map(|_| editor.step_search(4096).unwrap().unwrap())
            .find(|step| !matches!(step, SearchProgress::Pending { .. }))
            .expect("mapped invalidation reference scan stayed pending");
        if operation == 0x82 {
            assert_eq!(progress, SearchProgress::NotFound);
        } else {
            assert_eq!(progress, SearchProgress::Found(source));
            assert_eq!(editor.reference_hit().unwrap().bytes(), bytes);
        }
        cases += 1;
    }

    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for (opcode, text) in [(0x80, "#UD(mod)"), (0x81, "#UD(mod)"), (0x82, "#UD")] {
            let bytes = [0x66, 0x0f, 0x38, opcode, 0xeb, 3, 0x90, 0x90, 0x90, 0x90];
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
                .with_hiew_x86_decode();
            editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let rows = editor.code_rows(2).unwrap();
            assert_eq!(rows[0].instruction.bytes(), &bytes[..4]);
            assert_eq!(rows[0].instruction.text, text);
            assert!(rows[0].operand.is_none());
            assert_eq!(rows[1].branch_target().unwrap().address.get(), 9);
            editor.dispatch(Command::MoveCode(1)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(4));
            editor.dispatch(Command::Goto(FileOffset::new(9))).unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(4)))
            );
            cases += 1;
        }
    }
    cases
}

pub fn check_hiew_special_register_moves() -> usize {
    let mut cases = 0;
    for row in include_str!("x86-special-registers-hiew-8.63.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, _, _, _, input, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let (pairs, _) = input.as_bytes().as_chunks::<2>();
        let bytes: Vec<_> = pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        let instruction = &rows[0].instruction;
        assert_eq!(instruction.bytes(), &bytes[..shown.len() / 2], "{row}");
        assert!(rows[0].branch_target().is_none(), "{row}");
        assert!(instruction.address_operand.is_none(), "{row}");
        // The native renderer spells the operand-size override as "inc"/"dec".
        if expected.starts_with("mov ") || expected.starts_with("#UD") {
            let text = expected
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(instruction.text, text, "{row}");
        }
        cases += 1;
    }

    for (mode, bytes, compatible, portable) in [
        (
            DecodeMode::X86_32,
            [0x0f, 0x20, 0xcb],
            DecodeStatus::InvalidEncoding,
            DecodeStatus::InvalidEncoding,
        ),
        (
            DecodeMode::X86_32,
            [0x0f, 0x24, 0xdb],
            DecodeStatus::Decoded,
            DecodeStatus::InvalidEncoding,
        ),
        (
            DecodeMode::X86_64,
            [0x0f, 0x24, 0xf3],
            DecodeStatus::InvalidForMode,
            DecodeStatus::InvalidEncoding,
        ),
        (
            DecodeMode::X86_64,
            [0x0f, 0x20, 0x05],
            DecodeStatus::Decoded,
            DecodeStatus::Decoded,
        ),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.status, compatible, "{bytes:02x?}");
        assert_eq!(decode(&bytes, mode, 0).status, portable, "{bytes:02x?}");
        cases += 1;
    }

    for (mode, last, width) in [
        (DecodeMode::X86_32, u64::from(u32::MAX), 32),
        (DecodeMode::X86_64, u64::MAX, 64),
    ] {
        let bytes = [0x0f, 0x20, 0xc3];
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        for (start, status) in [
            (last - 2, DecodeStatus::Decoded),
            (last - 1, DecodeStatus::Unsupported),
        ] {
            editor
                .dispatch(Command::SetRawBase(VirtualAddress::new(start)))
                .unwrap();
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(rows[0].instruction.bytes(), &bytes);
            assert_eq!(rows[0].instruction.status, status);
            if status == DecodeStatus::Unsupported {
                assert!(
                    rows[0]
                        .instruction
                        .text
                        .contains(&format!("{width}-bit address space"))
                );
            }
            cases += 1;
        }
    }

    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let bytes = [0x0f, 0x20];
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        // HIEW 8.63 decodes an instruction cut off by the end of the file as
        // if zero bytes followed it, and the row keeps the stored bytes.
        assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
        assert_eq!(rows[0].instruction.bytes(), &bytes);
        assert!(rows[0].instruction.text.contains("cr0"));
        cases += 1;

        // A cut-off immediate is padding, so no stored byte becomes its value.
        let bytes = [0x83, 0xc0];
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
        assert_eq!(rows[0].instruction.bytes(), &bytes);
        assert_eq!(rows[0].instruction.x86_immediate_bytes, 0);
        cases += 1;

        for (prefix, branch) in [
            (&[0x0f, 0x20, 0x05][..], 3),
            (&[0x0f, 0x25][..], 2),
            (&[0xf0, 0x0f, 0x21][..], 3),
        ] {
            let mut bytes = vec![0x90; 10];
            bytes[..branch].copy_from_slice(prefix);
            bytes[branch..branch + 2].copy_from_slice(&[0xeb, 7 - branch as u8]);
            let mut editor =
                Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
            editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let rows = editor.code_rows(2).unwrap();
            assert_eq!(rows[0].instruction.bytes(), prefix);
            assert_eq!(rows[1].branch_target().unwrap().address.get(), 9);
            editor.dispatch(Command::Goto(FileOffset::new(9))).unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(branch as u64)))
            );
            cases += 1;
        }
    }
    cases
}

pub fn check_hiew_hint_boundaries() -> usize {
    let rows = check_hiew_boundaries(&[include_str!("x86-hints-hiew-8.63.tsv")]);
    let controls: &[(&[u8], &str)] = &[
        (&[0x0f, 0x0d, 0x4b, 0xeb], "prefetchw"),
        (&[0x0f, 0x18, 0x43, 0xeb], "prefetchnta"),
        (&[0x0f, 0x18, 0x4b, 0xeb], "prefetcht0"),
        (&[0x0f, 0x18, 0x53, 0xeb], "prefetcht1"),
        (&[0x0f, 0x18, 0x5b, 0xeb], "prefetcht2"),
        (&[0x0f, 0x1f, 0x43, 0xeb], "nop"),
        (&[0xf3, 0x0f, 0x1e, 0xfa], "endbr64"),
    ];
    for (bytes, mnemonic) in controls {
        let portable = decode(bytes, DecodeMode::X86_64, 0);
        assert_eq!(portable.status, DecodeStatus::Decoded);
        assert_eq!(portable.bytes(), *bytes);
        assert_eq!(portable.text.split_whitespace().next(), Some(*mnemonic));
    }

    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        // The unprefixed hint consumes the JNP bytes as ModR/M and displacement.
        // LOCK rejects the same form before ModR/M, making that JNP reachable.
        for (prefix, first) in [(0x90, 8), (0xf0, 3)] {
            let mut bytes = vec![0x90; 0x19];
            bytes[..5].copy_from_slice(&[prefix, 0x0f, 0x18, 0x7b, 0x13]);
            bytes[8..10].copy_from_slice(&[0xeb, 0x0e]);
            let mut editor =
                Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
            editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor
                .dispatch(Command::Goto(FileOffset::new(0x18)))
                .unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(first)))
            );
        }
    }
    rows + controls.len() + 6
}

pub fn check_hiew_group_nine_boundaries() -> usize {
    let cases = check_hiew_boundaries(&[include_str!("x86-group-nine-hiew-8.63.tsv")]);
    let portable_controls: &[(&[u8], &str)] = &[
        (&[0xf3, 0x0f, 0xc7, 0xf8], "rdpid rax"),
        (&[0x0f, 0xc7, 0x18], "xrstors [rax]"),
        (&[0x0f, 0xc7, 0x20], "xsavec [rax]"),
        (&[0x0f, 0xc7, 0x28], "xsaves [rax]"),
    ];
    for &(bytes, expected) in portable_controls {
        let decoded = decode(bytes, DecodeMode::X86_64, 0);
        assert_eq!(decoded.status, DecodeStatus::Decoded);
        assert_eq!(decoded.bytes(), bytes);
        assert_eq!(decoded.text, expected);
        assert_eq!(decoded.direct_branch, None);
    }
    cases + portable_controls.len()
}

pub fn check_hiew_predicate_boundaries() -> usize {
    let count = check_hiew_boundaries(&[include_str!("x86-predicate-hiew-8.63.tsv")]);
    let bytes = [0xc5, 0xe8, 0xc2, 0xcb, 0xff];
    let portable = decode(&bytes, DecodeMode::X86_64, 0);
    assert_eq!(portable.status, DecodeStatus::Decoded);
    assert_eq!(portable.bytes(), &bytes);
    assert_eq!(portable.text, "vcmpps xmm1,xmm2,xmm3,0xff");
    assert_eq!(portable.x86_immediate_bytes, 1);
    let cutoff = decode(&bytes[..4], DecodeMode::X86_64, 0);
    assert_eq!(cutoff.status, DecodeStatus::Truncated);
    assert_eq!(cutoff.bytes(), &bytes[..1]);
    count + 2
}

pub fn check_hiew_fma3_boundaries() -> usize {
    check_hiew_and_portable(include_str!("x86-fma3-hiew-8.63.tsv"), |bits, family| {
        matches!(
            (bits, family),
            ("32" | "64", "register" | "memory" | "scalar-lig") | ("64", "x64")
        )
    })
}

pub fn check_hiew_avx_lane_boundaries() -> usize {
    let count = check_hiew_and_portable(
        include_str!("x86-avx-lanes-hiew-8.63.tsv"),
        |bits, family| matches!(bits, "32" | "64") && family == "legal",
    );

    // The W=1 store keeps its full encoded width and its RIP-relative memory operand.
    let bytes = [0xc4, 0xe3, 0xfd, 0x19, 0x15, 8, 0, 0, 0, 1];
    let mut editor =
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false).with_hiew_x86_decode();
    let mode = DecodeMode::X86_64;
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    let decoded = &editor.code_rows(1).unwrap()[0].instruction;
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.bytes(), bytes);
    assert_eq!(
        decoded.address_operand,
        Some(hiewbie_core::instructions::AddressOperand::Memory(
            VirtualAddress::new(0x12)
        ))
    );
    assert_eq!(decoded.x86_displacement_bytes, 4);
    assert_eq!(decoded.x86_immediate_bytes, 1);

    let portable = decode(&bytes, mode, 0);
    assert_eq!(portable.status, DecodeStatus::InvalidEncoding);
    assert_eq!(portable.bytes(), &bytes[..1]);
    assert_eq!(portable.address_operand, None);
    count + 2
}

pub fn check_hiew_avx_move_and_conversion_boundaries() -> usize {
    let count = check_hiew_and_portable(
        include_str!("x86-avx-moves-hiew-8.63.tsv"),
        |bits, family| matches!((bits, family), ("32" | "64", "legal") | ("64", "long")),
    );
    let invalid_mod = [0xc5, 0xf9, 0x50, 0x8d, 0x11, 0x22, 0x33, 0x44];
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let portable = decode(&invalid_mod, mode, 0);
        assert_eq!(portable.status, DecodeStatus::InvalidEncoding);
        assert_eq!(portable.bytes(), &invalid_mod[..1]);
        assert_eq!(portable.address_operand, None);
    }
    count + 2
}

pub fn check_hiew_avx_control_boundaries() -> usize {
    let rows = check_hiew_and_portable(
        include_str!("x86-avx-control-hiew-8.63.tsv"),
        |bits, family| {
            matches!(
                (bits, family),
                ("32" | "64", "assembled") | ("64", "assembled-long")
            )
        },
    );
    let mut cases = rows;
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        for bytes in [
            [0xc5, 0xf0, 0x77, 0x90], // Reserved VEX.vvvv on VZEROUPPER.
            [0xc5, 0xfc, 0xae, 0x10], // VEX.L is reserved on VLDMXCSR.
            [0xc5, 0xf8, 0xae, 0xd3], // Register form of VLDMXCSR.
        ] {
            let portable = decode(&bytes, mode, 0x1000);
            assert_eq!(portable.status, DecodeStatus::InvalidEncoding);
            assert_eq!(portable.bytes(), &bytes[..1]);
            assert_eq!(portable.direct_branch, None);
            assert_eq!(portable.address_operand, None);
            cases += 1;
        }

        let incomplete = [0xc5, 0xf8, 0xae];
        let mut editor = Editor::new(Document::new(MemorySource::new(incomplete.to_vec())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        // Zeros take the place of the missing bytes, and AE /0 is undefined.
        assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[0].instruction.bytes(), &incomplete);
        assert!(rows[0].operand.is_none());
        cases += 1;

        // The rejected AE selector consumes EB. Both that byte and the
        // actual JMP at offset 8 would point to 0x48 if decoded as starts.
        let target = FileOffset::new(0x48);
        let mut bytes = vec![0x90; 0x49];
        bytes[..5].copy_from_slice(&[0xc5, 0xf8, 0xae, 0xeb, 0x43]);
        bytes[8..10].copy_from_slice(&[0xeb, 0x3e]);
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        for offset in [8, 3] {
            editor.dispatch(Command::Goto(target)).unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(offset)))
            );
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            cases += 1;
        }
    }
    cases
}

pub fn check_hiew_avx_memory_boundaries() -> usize {
    let rows = check_hiew_and_portable(
        include_str!("x86-avx-memory-hiew-8.63.tsv"),
        |bits, family| {
            matches!(
                (bits, family),
                ("32" | "64", "assembled") | ("64", "assembled-long")
            )
        },
    );
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let wide_integer_loads = [
            ([0xc4, 0xe2, 0x7d, 0x2a, 0x14, 0x88], "vmovntdqa"),
            ([0xc4, 0xe2, 0x7d, 0x30, 0x14, 0x88], "vpmovzxbw"),
        ];
        for (bytes, mnemonic) in wide_integer_loads {
            let portable = decode(&bytes, mode, 0);
            assert_eq!(portable.status, DecodeStatus::Decoded);
            assert_eq!(portable.bytes(), bytes);
            assert_eq!(portable.text.split_whitespace().next(), Some(mnemonic));
            assert!(portable.text.contains("ymm2,"));
        }
        let reserved = [0xc4, 0xe2, 0x71, 0x30, 0x14, 0x88];
        let portable = decode(&reserved, mode, 0);
        assert_eq!(portable.status, DecodeStatus::InvalidEncoding);
        assert_eq!(portable.bytes(), &reserved[..1]);

        // The rejected VMASKMOVPS stops at the opcode, so the ModR/M
        // byte starts a short jump in HIEW's aligned reference scan.
        let target = FileOffset::new(0x20);
        let mut bytes = vec![0x90; 0x21];
        bytes[..6].copy_from_slice(&[0xc4, 0xe2, 0x65, 0x2c, 0xeb, 0x1a]);
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(4)))
        );
    }

    // A valid RIP-relative masked store retains the whole address operand.
    let bytes = [0xc4, 0xe2, 0x65, 0x2f, 0x15, 0x17, 0, 0, 0];
    let mut editor =
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false).with_hiew_x86_decode();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let code_rows = editor.code_rows(1).unwrap();
    let instruction = &code_rows[0].instruction;
    assert_eq!(instruction.bytes(), bytes);
    assert_eq!(
        instruction.address_operand,
        Some(hiewbie_core::instructions::AddressOperand::Memory(
            VirtualAddress::new(0x20)
        ))
    );
    rows + 9
}

pub fn check_hiew_avx_arithmetic_boundaries() -> usize {
    let count = check_hiew_and_portable(
        include_str!("x86-avx-arithmetic-hiew-8.63.tsv"),
        |bits, family| matches!((bits, family), ("32" | "64", "legal") | ("64", "long")),
    );
    let reserved_vvvv = [0xc4, 0xe3, 0x71, 0xdf, 0xca, 0x1b];
    let modern_vaes = [0xc4, 0xe2, 0x6d, 0xdc, 0xcb];
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let invalid = decode(&reserved_vvvv, mode, 0);
        assert_eq!(invalid.status, DecodeStatus::InvalidEncoding);
        assert_eq!(invalid.bytes(), &reserved_vvvv[..1]);

        let valid = decode(&modern_vaes, mode, 0);
        assert_eq!(valid.status, DecodeStatus::Decoded);
        assert_eq!(valid.bytes(), modern_vaes);
        assert_eq!(valid.text, "vaesenc ymm1,ymm2,ymm3");
        assert_eq!(valid.address_operand, None);
    }
    count + 4
}

pub fn check_hiew_lane_operand_boundaries() -> usize {
    let count = check_hiew_and_portable(
        include_str!("x86-lane-operands-hiew-8.63.tsv"),
        |bits, family| matches!((bits, family), ("32" | "64", "legal") | ("64", "long")),
    );
    let invalid_mod = [0x66, 0x0f, 0xc5, 0x4c, 0xb3, 0xe0, 0xff];
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let portable = decode(&invalid_mod, mode, 0);
        assert_eq!(portable.status, DecodeStatus::InvalidEncoding);
        assert_eq!(portable.bytes(), &invalid_mod[..1]);
        assert_eq!(portable.address_operand, None);
    }
    count + 3
}

pub fn check_hiew_rtm_boundaries() -> usize {
    let mut cases = check_hiew_boundaries(&[include_str!("x86-rtm-hiew-8.63.tsv")]);
    let address = 0x1000;
    for bits in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let short_begin = [0xc7, 0xf8, 0x20, 0];
        let wide_begin = [0xc7, 0xf8, 0x20, 0, 0, 0];
        let begin: &[u8] = if bits == DecodeMode::X86_16 {
            &short_begin
        } else {
            &wide_begin
        };
        for (mnemonic, bytes) in [
            ("xabort", &[0xc6, 0xf8, 0x42][..]),
            ("xbegin", begin),
            ("xend", &[0x0f, 0x01, 0xd5][..]),
            ("xtest", &[0x0f, 0x01, 0xd6][..]),
        ] {
            let decoded = decode(bytes, bits, address);
            assert_eq!(decoded.status, DecodeStatus::Decoded);
            assert_eq!(decoded.bytes(), bytes);
            assert_eq!(decoded.text.split_whitespace().next(), Some(mnemonic));
            assert_eq!(
                decoded
                    .direct_branch
                    .map(|branch| (branch.address.get(), branch.mode)),
                (mnemonic == "xbegin").then_some((address + bytes.len() as u64 + 0x20, bits)),
            );
            cases += 1;
        }
    }
    cases
}

pub fn check_hiew_crc_movbe_boundaries() -> usize {
    let rows = check_hiew_boundaries(&[include_str!("x86-crc-movbe-hiew-8.63.tsv")]);
    let mode = DecodeMode::X86_64;
    let address = 0x1000;
    let rip_crc = [0xf2, 0x0f, 0x38, 0xf1, 0x0d, 4, 0, 0, 0];
    let wide_movbe = [0x66, 0x48, 0x0f, 0x38, 0xf0, 0x08];
    for (bytes, operands, target) in [
        (&rip_crc[..], "ecx", Some(0x100d)),
        (&wide_movbe[..], "rcx", None),
    ] {
        let decoded = decode(bytes, mode, address);
        assert_eq!(decoded.status, DecodeStatus::Decoded);
        assert_eq!(decoded.bytes(), bytes);
        assert_eq!(
            decoded
                .text
                .split_whitespace()
                .nth(1)
                .unwrap()
                .split(',')
                .next(),
            Some(operands)
        );
        assert_eq!(
            decoded.address_operand,
            target.map(|value| hiewbie_core::instructions::AddressOperand::Memory(
                VirtualAddress::new(value)
            ))
        );
        let truncated = decode(&bytes[..bytes.len() - 1], mode, address);
        assert_eq!(truncated.status, DecodeStatus::Truncated);
        assert_eq!(truncated.bytes(), &bytes[..1]);
    }

    // The rejected MOVBE leaves EB available as the aligned short JMP.
    let bytes = vec![0x0f, 0x38, 0xf0, 0xeb, 3, 0x90, 0x90, 0x90, 0x90];
    let mut editor =
        Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(3)))
    );
    rows + 5
}

pub fn check_hiew_sse4a_vmx_boundaries() -> usize {
    let rows = check_hiew_boundaries(&[include_str!("x86-sse4a-vmx-hiew-8.63.tsv")]);
    let mode = DecodeMode::X86_64;
    let address = 0x1000;
    for (bytes, mnemonic) in [
        (&[0x66, 0x0f, 0x78, 0xc0, 7, 5][..], "extrq"),
        (&[0x66, 0x0f, 0x79, 0xd1][..], "extrq"),
        (&[0xf2, 0x0f, 0x78, 0xc1, 7, 5][..], "insertq"),
        (&[0xf2, 0x0f, 0x79, 0xd1][..], "insertq"),
    ] {
        let decoded = decode(bytes, mode, address);
        assert_eq!(decoded.status, DecodeStatus::Decoded);
        assert_eq!(decoded.bytes(), bytes);
        assert_eq!(decoded.text.split_whitespace().next(), Some(mnemonic));
        let truncated = decode(&bytes[..bytes.len() - 1], mode, address);
        assert_eq!(truncated.status, DecodeStatus::Truncated);
    }
    let invalid = decode(&[0x66, 0x0f, 0x78, 0x08, 7, 5], mode, address);
    assert_eq!(invalid.status, DecodeStatus::InvalidEncoding);
    assert_eq!(invalid.address_operand, None);

    let vmread = decode(&[0x0f, 0x78, 0x05, 4, 0, 0, 0], mode, address);
    assert_eq!(vmread.status, DecodeStatus::Decoded);
    assert_eq!(vmread.x86_displacement_bytes, 4);
    assert_eq!(
        vmread.address_operand,
        Some(hiewbie_core::instructions::AddressOperand::Memory(
            VirtualAddress::new(0x100b)
        ))
    );

    // Both branches point at offset 10. Only bytewise F6 may start in the
    // EXTRQ immediates at offset 4.
    let bytes = vec![0x66, 0x0f, 0x78, 0x08, 0xeb, 4, 0xeb, 2, 0x90, 0x90, 0x90];
    let mut editor =
        Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    for offset in [6, 4] {
        editor.dispatch(Command::Goto(FileOffset::new(10))).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(offset)))
        );
        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    }

    rows + 12
}

pub fn check_hiew_sse_legacy_control_boundaries() -> usize {
    let rows = check_hiew_boundaries(&[include_str!("x86-sse-legacy-controls-hiew-8.63.tsv")]);
    let mode = DecodeMode::X86_64;
    for (hex, mnemonic, target) in [
        ("660F3A08CA0A", "roundps", None),
        ("660F3A09CA81", "roundpd", None),
        ("660F3A0A0D04000000FF", "roundss", Some(0x100e)),
        ("66410F3A0B0B81", "roundsd", None),
        ("0F3A0FCAFF", "palignr", None),
        ("660F3A0FCAFF", "palignr", None),
        ("660F3A40CA81", "dpps", None),
        ("660F3A41CA81", "dppd", None),
        ("660F3A42CA81", "mpsadbw", None),
        ("0F3808CA", "psignb", None),
        ("660F3809CA", "psignw", None),
        ("660F381E0D04000000", "pabsd", Some(0x100d)),
    ] {
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
        let decoded = decode(&bytes, mode, 0x1000);
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{hex}");
        assert_eq!(decoded.bytes(), bytes, "{hex}");
        assert_eq!(
            decoded.text.split_whitespace().next(),
            Some(mnemonic),
            "{hex}"
        );
        assert_eq!(decoded.direct_branch, None, "{hex}");
        assert_eq!(
            decoded.address_operand,
            target.map(
                |address| hiewbie_core::instructions::AddressOperand::Memory(VirtualAddress::new(
                    address
                ))
            ),
            "{hex}"
        );
        let truncated = decode(&bytes[..bytes.len() - 1], mode, 0x1000);
        assert_eq!(truncated.status, DecodeStatus::Truncated, "{hex}");
        assert_eq!(truncated.bytes(), &bytes[..1], "{hex}");
    }

    // The rejected ROUNDPS leaves its would-be ModR/M as the aligned JMP.
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let bytes = vec![0x0f, 0x3a, 0x08, 0xeb, 3, 0x90, 0x90, 0x90, 0x90];
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(3)))
        );
    }

    rows + 27
}

pub fn check_hiew_legacy_simd_map() -> usize {
    let corpus = include_str!("x86-sse-map-hiew-8.63.tsv");
    let mut cases = check_hiew_boundaries(&[corpus]);
    for row in corpus.lines().filter(|row| !row.starts_with('#')) {
        let [bits, family, _, source, hex, _, _]: [&str; 7] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        if !matches!(family, "memory" | "register-prefix") || !source.starts_with("66 / ") {
            continue;
        }
        let name = source.rsplit(" / ").next().unwrap();
        if name == "movntdqa" && family == "register-prefix" {
            continue;
        }
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
        let decoded = decode(&bytes, mode, 0x1000);
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
        assert_eq!(decoded.bytes(), bytes, "{row}");
        assert_eq!(decoded.text.split_whitespace().next(), Some(name), "{row}");
        assert!(decoded.address_operand.is_none(), "{row}");
        assert!(decoded.direct_branch.is_none(), "{row}");
        let short = decode(&bytes[..bytes.len() - 1], mode, 0x1000);
        assert_eq!(short.status, DecodeStatus::Truncated, "{row}");
        assert_eq!(short.bytes(), &bytes[..1], "{row}");
        cases += 2;
    }

    let rip_relative = decode(
        &[0x66, 0x0f, 0x38, 0x20, 0x0d, 4, 0, 0, 0],
        DecodeMode::X86_64,
        0x1000,
    );
    assert_eq!(rip_relative.text, "pmovsxbw xmm1,[0x100d]");
    assert_eq!(
        rip_relative.address_operand,
        Some(hiewbie_core::instructions::AddressOperand::Memory(
            VirtualAddress::new(0x100d),
        ))
    );
    cases += 1;

    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let register_form = [0x66, 0x0f, 0x38, 0x2a, 0xca];
        assert_ne!(
            decode(&register_form, mode, 0).status,
            DecodeStatus::Decoded
        );
        let mut editor = Editor::new(
            Document::new(MemorySource::new(register_form.to_vec())),
            false,
        )
        .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.text, "movntdqa xmm1,xmm2");
        assert!(rows[0].instruction.address_operand.is_none());
        assert!(rows[0].branch_target().is_none());

        // PTEST without the mandatory prefix leaves its would-be ModR/M as
        // the next opcode. Aligned F6 must find the short branch there.
        let bytes = vec![0x0f, 0x38, 0x17, 0xeb, 3, 0x90, 0x90, 0x90, 0xc3];
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(3)))
        );
        cases += 3;
    }
    cases
}

pub fn check_hiew_extension_boundaries() -> usize {
    let rows = check_hiew_boundaries(&[include_str!("x86-extension-boundaries-hiew-8.63.tsv")]);
    let mut cases = rows;
    for (modes, bytes, mnemonic) in [
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64][..],
            &[0x8f, 0xe8, 0x6c, 0xa2, 0xcb, 0x40][..],
            "vpcmov",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0x8f, 0xe9, 0x60, 0x92, 0xca],
            "vprotd",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0x8f, 0xea, 0x78, 0x10, 0xc8, 0x10, 5, 0, 0],
            "bextr",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0x66, 0x0f, 0x38, 0xf6, 0xc8],
            "adcx",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0xf3, 0x0f, 0x38, 0xf6, 0xc8],
            "adox",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0x0f, 0x38, 0xf6, 0x08],
            "wrssd",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0x0f, 0x01, 0xee],
            "rdpkru",
        ),
        (
            &[DecodeMode::X86_32, DecodeMode::X86_64],
            &[0x0f, 0x01, 0xef],
            "wrpkru",
        ),
        (&[DecodeMode::X86_64], &[0xf3, 0x0f, 0xae, 0xc0], "rdfsbase"),
        (
            &[DecodeMode::X86_64],
            &[0xf3, 0x49, 0x0f, 0xae, 0xd8],
            "wrgsbase",
        ),
        (
            &[DecodeMode::X86_64],
            &[0xf3, 0x0f, 0xae, 0x60, 0x40],
            "ptwrite",
        ),
    ] {
        for &mode in modes {
            let decoded = decode(bytes, mode, 0);
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{mode:?} {mnemonic}");
            assert_eq!(decoded.bytes(), bytes, "{mnemonic}");
            assert_eq!(decoded.text.split_whitespace().next(), Some(mnemonic));
            assert_eq!(decoded.direct_branch, None, "{mnemonic}");
            let truncated = decode(&bytes[..bytes.len() - 1], mode, 0);
            assert_eq!(truncated.status, DecodeStatus::Truncated, "{mnemonic}");
            assert_eq!(truncated.bytes(), &bytes[..1], "{mnemonic}");
            cases += 2;
        }
    }

    for (bytes, target, aligned, bytewise) in [
        (&[0x0f, 0x38, 0xf6, 0xeb, 2, 0x90, 0x90, 0x90][..], 7, 3, 3),
        (
            &[0xf3, 0x0f, 0xae, 0x25, 0xeb, 4, 0, 0, 0xeb, 0, 0x90][..],
            10,
            8,
            4,
        ),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
            .with_hiew_x86_decode();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
            .unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        for expected in [aligned, bytewise] {
            editor
                .dispatch(Command::Goto(FileOffset::new(target)))
                .unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(expected))),
                "{bytes:02x?}"
            );
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            cases += 1;
        }
    }
    cases
}

pub fn check_hiew_sha_boundaries() -> usize {
    check_hiew_and_portable(include_str!("x86-sha-hiew-8.63.tsv"), |_, family| {
        !matches!(family, "neighbor" | "prefixed")
    })
}

pub fn check_hiew_group_two_rows() -> usize {
    let mut cases = check_hiew_boundaries(&[include_str!("x86-group-two-hiew-8.63.tsv")]);
    let modes = [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64];
    for (mode, register) in modes.into_iter().zip(["ax", "eax", "eax"]) {
        // EB in the shift displacement and the JMP at offset 8 would
        // both target 0x15 if treated as instruction starts.
        let mut bytes = vec![0x90; 0x16];
        bytes[..10].copy_from_slice(&[0xc1, 0x73, 0xeb, 0x11, 0xd1, 0xe0, 0xd1, 0xf0, 0xeb, 0x0b]);
        bytes[0x15] = 0xc3;
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[0].instruction.bytes(), &[0xc1, 0x73, 0xeb, 0x11]);
        assert!(rows[0].instruction.text.starts_with("sal "));
        assert_eq!(rows[1].instruction.text, format!("shl {register},0x1"));
        assert_eq!(rows[2].instruction.text, format!("sal {register},0x1"));
        let portable = decode(&[0xd1, 0xf0], mode, 0);
        assert_eq!(portable.text, format!("shl {register},0x1"));
        assert_eq!(portable.bytes(), &[0xd1, 0xf0]);
        cases += 4;

        for offset in [8, 2] {
            editor
                .dispatch(Command::Goto(FileOffset::new(0x15)))
                .unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(offset)))
            );
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            cases += 1;
        }
    }
    cases
}

pub fn check_hiew_packed_shift_boundaries() -> usize {
    check_hiew_and_portable(
        include_str!("x86-packed-shifts-hiew-8.63.tsv"),
        |bits, family| matches!((bits, family), ("32" | "64", "legal") | ("64", "long")),
    )
}

pub fn check_hiew_sse42_string_boundaries() -> usize {
    let count = check_hiew_and_portable(
        include_str!("x86-sse42-strings-hiew-8.63.tsv"),
        |bits, family| {
            matches!(
                (bits, family),
                ("32" | "64", "legacy" | "legal") | ("64", "long")
            )
        },
    );
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        for flags in [0x71, 0x75, 0x7d] {
            let bytes = [0xc4, 0xe3, flags, 0x60, 0xd3, 0];
            let decoded = decode(&bytes, mode, 0);
            assert_eq!(decoded.status, DecodeStatus::InvalidEncoding);
            assert_eq!(decoded.bytes(), &bytes[..1]);
            assert_eq!(decoded.address_operand, None);
        }
    }
    for (opcode, mnemonic) in [
        (0x60, "pcmpestrm"),
        (0x61, "pcmpestri"),
        (0x62, "pcmpistrm"),
        (0x63, "pcmpistri"),
    ] {
        // In 16-bit addressing this ModR/M uses SI and consumes no SIB byte.
        let bytes = [0x66, 0x0f, 0x3a, opcode, 0x54, 0xb3, 0xe0];
        let decoded = decode(&bytes, DecodeMode::X86_16, 0);
        assert_eq!(decoded.status, DecodeStatus::Decoded);
        assert_eq!(decoded.bytes(), bytes);
        assert!(decoded.text.starts_with(mnemonic), "{}", decoded.text);
        assert_eq!(decoded.address_operand, None);
        let short = decode(&bytes[..6], DecodeMode::X86_16, 0);
        assert_eq!(short.status, DecodeStatus::Truncated);
    }
    count + 14
}

pub fn check_hiew_bit_manipulation_boundaries() -> usize {
    check_hiew_and_portable(
        include_str!("x86-bit-manipulation-hiew-8.63.tsv"),
        |bits, family| matches!((bits, family), ("32" | "64", "legal") | ("64", "long")),
    )
}

fn check_hiew_and_portable(corpus: &str, portable: impl Fn(&str, &str) -> bool) -> usize {
    let mut cases = check_hiew_boundaries(&[corpus]);
    for record in corpus.lines().filter(|row| !row.starts_with('#')) {
        let fields: Vec<_> = record.split('\t').collect();
        let [bits, family, _, source, input, ..] = fields.as_slice() else {
            panic!("malformed x86 fixture row: {record}");
        };
        if !portable(bits, family) {
            continue;
        }
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let bytes: Vec<_> = (0..input.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&input[index..index + 2], 16).unwrap())
            .collect();
        let address = 0x1000;
        let decoded = decode(&bytes, mode, address);
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{record}");
        assert_eq!(decoded.bytes(), bytes, "{record}");
        assert_eq!(
            decoded.text.split_whitespace().next(),
            source.split_whitespace().next(),
            "{record}"
        );
        assert_eq!(decoded.direct_branch, None, "{record}");
        if let Some((_, address_source)) = source.split_once("[rip") {
            let (displacement, _) = address_source.split_once(']').unwrap();
            let displacement = displacement.replace(' ', "").parse::<i64>().unwrap();
            let target = (address + bytes.len() as u64)
                .checked_add_signed(displacement)
                .unwrap();
            assert_eq!(decoded.x86_displacement_bytes, 4, "{record}");
            assert_eq!(
                decoded.address_operand,
                Some(hiewbie_core::instructions::AddressOperand::Memory(
                    VirtualAddress::new(target)
                )),
                "{record}"
            );
        }
        let truncated = decode(&bytes[..bytes.len() - 1], mode, address);
        assert_eq!(truncated.status, DecodeStatus::Truncated, "{record}");
        assert_eq!(truncated.bytes(), &bytes[..1], "{record}");
        assert_eq!(truncated.address_operand, None, "{record}");
        cases += 2;
    }
    cases
}

fn check_hiew_boundaries(corpora: &[&str]) -> usize {
    let rows = corpora
        .iter()
        .flat_map(|corpus| corpus.lines())
        .filter(|row| !row.starts_with('#'));
    let mut cases = 0;
    for row in rows {
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, _, _, _, input, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        assert!(input.starts_with(shown), "{row}");
        let mut bytes = vec![0x90; 16];
        for (index, byte) in bytes.iter_mut().take(input.len() / 2).enumerate() {
            *byte = u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap();
        }
        let expected_bytes = bytes[..shown.len() / 2].to_vec();
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), false).with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        let decoded = &rows[0].instruction;
        assert_eq!(decoded.bytes(), expected_bytes, "{row}");
        assert!(rows[0].branch_target().is_none(), "{row}");
        if expected.starts_with("#UD") {
            assert_eq!(decoded.status, DecodeStatus::InvalidEncoding, "{row}");
            assert_eq!(decoded.text, *expected, "{row}");
            assert!(decoded.address_operand.is_none(), "{row}");
        } else {
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
        }
        cases += 1;
    }

    cases
}

pub fn check_hiew_3dnow_boundaries() -> usize {
    let mut cases = 0;
    for row in include_str!("x86-3dnow-hiew-8.63.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, _, _, _, input, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let (pairs, _) = input.as_bytes().as_chunks::<2>();
        let bytes: Vec<_> = pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let length = shown.len() / 2;
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false)
            .with_hiew_x86_decode();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_rows(1).unwrap();
        let instruction = &rows[0].instruction;
        assert_eq!(instruction.bytes(), &bytes[..length], "{row}");
        assert_eq!(
            instruction.text.split_ascii_whitespace().next(),
            expected.split_ascii_whitespace().next(),
            "{row}"
        );
        assert_eq!(
            instruction.text.ends_with(",mm?"),
            expected.ends_with(",mm?"),
            "{row}"
        );
        assert!(rows[0].branch_target().is_none(), "{row}");
        assert!(instruction.address_operand.is_none(), "{row}");
        assert_eq!(
            instruction.status,
            if expected.starts_with('#') {
                DecodeStatus::InvalidEncoding
            } else {
                DecodeStatus::Decoded
            },
            "{row}"
        );
        cases += 1;

        if expected.starts_with("#3D") || !expected.starts_with('#') && length >= 4 {
            let portable = decode(&bytes[..length], mode, 0);
            let short = decode(&bytes[..length - 1], mode, 0);
            if expected.starts_with("#3D") {
                assert_eq!(portable.status, DecodeStatus::InvalidEncoding, "{row}");
                assert_eq!(portable.bytes(), &bytes[..1], "{row}");
            } else {
                assert_eq!(portable.status, DecodeStatus::Decoded, "{row}");
                assert_eq!(portable.bytes(), &bytes[..length], "{row}");
            }
            assert_eq!(short.status, DecodeStatus::Truncated, "{row}");
            cases += 2;
        }
    }
    cases
}

fn check_extension_profile_neighbors() -> usize {
    use DecodeMode::{X86_16, X86_32, X86_64};

    let cases: &[(&[u8], DecodeMode, &str)] = &[
        (&[0x0f, 0x38, 0xf0, 0x03], X86_16, "movbe ax,[bp+di]"),
        (&[0x66, 0x0f, 0x38, 0xf0, 0x03], X86_16, "movbe eax,[bp+di]"),
        (&[0xf2, 0x0f, 0x79, 0xc1], X86_16, "insertq xmm0,xmm1"),
        (
            &[0x66, 0x0f, 0xae, 0x74, 0x8c, 0x08],
            X86_32,
            "clwb [esp+ecx*4+0x8]",
        ),
        (
            &[0xc4, 0xe2, 0x79, 0x13, 0xc1],
            X86_32,
            "vcvtph2ps xmm0,xmm1",
        ),
        (
            &[0xc4, 0xe2, 0x7d, 0x18, 0xc1],
            X86_32,
            "vbroadcastss ymm0,xmm1",
        ),
        (
            &[0xc4, 0xe2, 0x75, 0x36, 0xc2],
            X86_64,
            "vpermd ymm0,ymm1,ymm2",
        ),
        (
            &[0xc4, 0xe2, 0x75, 0x2e, 0x00],
            X86_64,
            "vmaskmovps [rax],ymm1,ymm0",
        ),
        (
            &[0xc4, 0xe3, 0x71, 0x44, 0xc2, 0x11],
            X86_64,
            "vpclmulhqhqdq xmm0,xmm1,xmm2",
        ),
    ];
    for &(bytes, mode, text) in cases {
        let row = decode(bytes, mode, 0);
        assert_eq!(row.status, DecodeStatus::Decoded, "{bytes:02X?}");
        assert_eq!(row.bytes(), bytes);
        assert_eq!(row.text, text);
        assert!(row.direct_branch.is_none());
        assert!(row.address_operand.is_none());
        let short = decode(&bytes[..bytes.len() - 1], mode, 0);
        assert_eq!(short.status, DecodeStatus::Truncated);
        assert_eq!(short.bytes(), &bytes[..1]);
    }
    cases.len() * 2
}

pub fn check_legacy_mode_diagnostics() -> usize {
    let legacy_cases = [
        (&[0x06][..], "push es"),
        (&[0x07][..], "pop es"),
        (&[0x0e][..], "push cs"),
        (&[0x16][..], "push ss"),
        (&[0x17][..], "pop ss"),
        (&[0x1e][..], "push ds"),
        (&[0x1f][..], "pop ds"),
        (&[0x60][..], "pusha"),
        (&[0x66, 0x60][..], "pushad"),
        (&[0x66, 0x61][..], "popad"),
        (&[0xd4, 0x0a][..], "aam 0xa"),
        (&[0xce][..], "into"),
    ];
    for (bytes, mnemonic) in legacy_cases {
        let legacy = decode(bytes, DecodeMode::X86_16, 0);
        assert_eq!(legacy.status, DecodeStatus::Decoded);
        assert_eq!(legacy.text, mnemonic);
        let long = decode(bytes, DecodeMode::X86_64, 0);
        assert_eq!(long.status, DecodeStatus::InvalidForMode, "{bytes:02X?}");
        assert_eq!(long.bytes(), &bytes[..1]);
        assert_eq!(long.direct_branch, None);
    }
    let other_cases = [
        &[0x62, 0, 0, 0, 0, 0][..],
        &[0xc4, 0][..],
        &[0xc5, 0][..],
        &[0xf0, 0x60][..],
        &[0x48, 0x60][..],
        &[0xd4][..],
        &[0x66, 0xd5][..],
    ];
    for bytes in other_cases {
        let row = decode(bytes, DecodeMode::X86_64, 0);
        assert_ne!(row.status, DecodeStatus::InvalidForMode, "{bytes:02X?}");
        assert_eq!(row.bytes(), &bytes[..1], "{bytes:02X?}");
    }
    let valid = decode(&[0x0f, 0xa1], DecodeMode::X86_64, 0);
    assert_eq!(valid.status, DecodeStatus::Decoded);
    assert_eq!(valid.text, "pop fs");
    for (bytes, mnemonic) in [
        (&[0xc6, 0xf8, 0x11][..], "xabort"),
        (&[0xc7, 0xf8, 0, 0, 0, 0][..], "xbegin"),
    ] {
        let row = decode(bytes, DecodeMode::X86_64, 0);
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), bytes);
        assert!(row.text.starts_with(mnemonic), "{}", row.text);
    }
    legacy_cases.len() * 2 + other_cases.len() + 3
}

pub fn check_branch_widths() -> usize {
    use DecodeMode::{X86_16, X86_32, X86_64};

    // The address is the instruction start. Relative jumps add their
    // displacement to the next IP at the architectural operand width.
    let cases = [
        (&[0xeb, 0][..], X86_16, 0xffff, 1),
        (&[0xeb, 0][..], X86_32, 0xffff_fffe, 0),
        (&[0xeb, 0][..], X86_64, u64::MAX - 1, 0),
        (&[0x66, 0xe9, 0, 0, 0, 0][..], X86_16, 0xfffc, 0x10002),
        (&[0x66, 0xe9, 0, 0][..], X86_32, 0x1_fffe, 2),
        (&[0x66, 0xe9, 0, 0, 0, 0][..], X86_64, u64::MAX - 5, 0),
    ];
    for (bytes, mode, start, destination) in cases {
        let row = decode(bytes, mode, start);
        assert_eq!(row.status, DecodeStatus::Decoded, "{bytes:02X?} in {mode}");
        assert_eq!(row.bytes(), bytes, "{bytes:02X?} in {mode}");
        assert_eq!(row.address, VirtualAddress::new(start));
        assert_eq!(
            row.direct_branch,
            Some(BranchTarget {
                address: VirtualAddress::new(destination),
                mode
            }),
            "{bytes:02X?} in {mode}",
        );
    }
    cases.len()
}

pub fn check_flat_branch_sources() -> usize {
    let mode = DecodeMode::X86_32;
    let base = VirtualAddress::new(0xffff_fff0);
    let target = FileOffset::new(8);
    let mut cases = 0;
    for (start, opcode, displacement, fits, diagnostic) in [
        (11, &[0xe9][..], &[0xf8, 0xff, 0xff, 0xff][..], true, false),
        (14, &[0xe9], &[0xf5, 0xff, 0xff, 0xff], false, true),
        (16, &[0xe9], &[0xf3, 0xff, 0xff, 0xff], false, false),
        (13, &[0x2e, 0xeb], &[0xf8], true, false),
        (14, &[0x2e, 0xeb], &[0xf7], false, true),
    ] {
        let source = FileOffset::new(start as u64);
        let instruction = [opcode, displacement].concat();
        let mut bytes = vec![0x90; 24];
        bytes[start..start + instruction.len()].copy_from_slice(&instruction);
        for hiew in [false, true] {
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
            if hiew {
                editor = editor.with_hiew_x86_decode();
            }
            for command in [
                Command::SetDecodeMode(Some(mode)),
                Command::SetRawBase(base),
                Command::SetMode(ViewMode::Code),
                Command::Goto(source),
            ] {
                editor.dispatch(command).unwrap();
            }
            let row = &editor.code_viewport(source, 1).unwrap()[0];
            assert_eq!(row.instruction.bytes(), instruction);
            assert_eq!(
                row.branch_number,
                fits.then_some(1),
                "offset {start:x}, HIEW {hiew}"
            );
            assert_eq!(
                row.instruction.status,
                if diagnostic {
                    DecodeStatus::Unsupported
                } else {
                    DecodeStatus::Decoded
                }
            );
            if diagnostic {
                assert!(row.instruction.text.contains("32-bit address space"));
            }
            let history = editor.navigation_order();
            let follow = editor.dispatch(Command::FollowBranch(1));
            if fits {
                follow.unwrap();
                assert_eq!(editor.cursor(), target);
                editor.dispatch(Command::ReturnBranch).unwrap();
            } else {
                assert!(follow.is_err());
                assert_eq!(editor.navigation_order(), history);
            }
            assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
            for bytewise in [false, true] {
                if bytewise {
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                editor.dispatch(Command::Goto(target)).unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: Some(false),
                    })
                    .unwrap();
                let progress = (0..32)
                    .map(|_| editor.step_reference_list(64).unwrap())
                    .find(|&progress| progress != ReferenceListProgress::Scanning);
                assert_eq!(progress, Some(ReferenceListProgress::Complete));
                let hit = editor
                    .reference_list()
                    .unwrap()
                    .hits()
                    .iter()
                    .find(|hit| hit.source.offset == source);
                assert_eq!(hit.is_some(), fits);
                if let Some(hit) = hit {
                    assert_eq!(hit.kind, ReferenceKind::Branch);
                    assert_eq!(hit.bytes(), instruction);
                }
                cases += 1;
            }
        }
    }

    for (instruction, mode, start, bitness) in [
        (&[0xff, 0x25, 4, 0, 0, 0][..], mode, 0xffff_fffb, "32-bit"),
        (
            &[0x66, 0xe9, 0, 0, 0, 0],
            DecodeMode::X86_64,
            u64::MAX - 4,
            "64-bit",
        ),
    ] {
        let row = decode(instruction, mode, start);
        assert_eq!(row.status, DecodeStatus::Unsupported);
        assert!(row.text.contains(bitness));
        assert_eq!(row.bytes(), instruction);
        assert_eq!(row.direct_branch, None);
        assert_eq!(row.address_operand, None);
        cases += 1;
    }
    cases
}
