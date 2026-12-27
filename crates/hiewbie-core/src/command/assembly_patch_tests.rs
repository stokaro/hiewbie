use std::collections::BTreeSet;

use sha2::{Digest, Sha256};

use crate::formats::{Endian, FileRange, VirtualAddress};
use crate::instructions::{
    DecodeMode, DecodeStatus, DecodedInstruction, InstructionProfile, decode_in_profile, decode_one,
};
use crate::{
    AssemblyPadding, AssemblyReplay, AssemblySpan, ByteSource, Command, CommandScript, Document,
    Editor, Error, FileOffset, MemorySource, ViewMode,
};

use crate::aarch64_images;

fn raw(bytes: &[u8], mode: DecodeMode, read_only: bool) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), read_only);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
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

#[test]
fn x86_short_patch_writes_only_its_prefix_and_has_one_undo_boundary() {
    let original = [0xb8, 1, 0, 0, 0, 0xcc];
    let mut editor = raw(&original, DecodeMode::X86_32, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let patch = editor
        .preview_assembly_patch(
            "nop",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.address(), VirtualAddress::new(0x1000));
    assert_eq!(patch.range().offset, FileOffset::new(0));
    assert_eq!(patch.range().len, 5);
    assert_eq!(patch.original(), &original[..5]);
    assert_eq!(patch.replacement(), [0x90]);
    assert_eq!(logical(&mut editor), original);
    assert_eq!(editor.document().generation(), 0);

    editor.apply_assembly_patch(&patch).unwrap();
    let replaced = [0x90, 1, 0, 0, 0, 0xcc];
    assert_eq!(logical(&mut editor), replaced);
    assert_eq!(editor.cursor(), FileOffset::new(1));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document_mut().undo().unwrap());
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(&mut editor), replaced);
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn mapped_x86_ip_relative_assembly_preserves_the_operand_and_edit_boundary() {
    let mut image = crate::symbol_fixtures::pe64();
    let original = [0x8b, 5, 0xfc, 0xff, 0xff, 0xff];
    image[0x200..0x206].copy_from_slice(&original);
    let source = MemorySource::new(image.clone());
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x200)))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();

    let (mode, decoded) = editor.assembly_site().unwrap();
    assert_eq!(mode, DecodeMode::X86_64);
    assert_eq!(decoded.address, VirtualAddress::new(0x140001000));
    assert_eq!(decoded.text, "mov          eax,[000000202]");
    // The other candidate has the whole address in the instruction.
    let candidates = editor.assemble_at_cursor(&decoded.text).unwrap();
    assert_eq!(candidates[0], original);
    assert_eq!(candidates[1..], [[0xa1, 2, 0x10, 0, 0x40, 1, 0, 0, 0]]);

    let patch = editor
        .preview_assembly_patch(
            "mov eax,[rip][+4]",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.original(), original);
    assert_eq!(patch.replacement(), [0x8b, 5, 4, 0, 0, 0]);
    assert_eq!(logical(&mut editor), image);
    editor.apply_assembly_patch(&patch).unwrap();
    let mut changed = image.clone();
    changed[0x200..0x206].copy_from_slice(patch.replacement());
    assert_eq!(logical(&mut editor), changed);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), image);
    assert!(!editor.document_mut().undo().unwrap());
}

#[test]
fn mapped_vex_reassembly_can_retain_the_original_prefix_and_rip_displacement() {
    let mut image = crate::symbol_fixtures::pe64();
    let original = [0xc4, 0xe1, 0xe8, 0x58, 0x0d, 0xf8, 0xff, 0xff, 0xff];
    image[0x200..0x209].copy_from_slice(&original);
    let source = MemorySource::new(image.clone());
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x200)))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();

    let (mode, decoded) = editor.assembly_site().unwrap();
    assert_eq!(mode, DecodeMode::X86_64);
    assert_eq!(decoded.address, VirtualAddress::new(0x140001000));
    let encodings = editor.assemble_at_cursor(&decoded.text).unwrap();
    assert!(encodings.iter().any(|candidate| candidate == &original));
    let patch = editor
        .preview_assembly_patch(
            &decoded.text,
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.original(), original);
    assert_eq!(patch.replacement(), original);
    assert_eq!(logical(&mut editor), image);
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn mapped_x86_patch_can_keep_the_full_displacement_width() {
    let mut image = crate::symbol_fixtures::pe64();
    let original = [0x8b, 0x83, 0, 0, 0, 0];
    image[0x200..0x206].copy_from_slice(&original);
    let source = MemorySource::new(image.clone());
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(0x200)))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();

    let (mode, decoded) = editor.assembly_site().unwrap();
    assert_eq!(mode, DecodeMode::X86_64);
    assert_eq!(decoded.address, VirtualAddress::new(0x140001000));
    let encodings = editor.assemble_at_cursor(&decoded.text).unwrap();
    assert_eq!(encodings[0], [0x8b, 0x03]);
    assert!(encodings.contains(&original.to_vec()));

    let source = "mov eax,[rbx-4]";
    let updated = [0x8b, 0x83, 0xfc, 0xff, 0xff, 0xff];
    let candidates = editor.assemble_at_cursor(source).unwrap();
    let full_width = candidates
        .iter()
        .position(|bytes| bytes == &updated)
        .unwrap();
    let patch = editor
        .preview_assembly_patch(
            source,
            full_width,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(patch.original(), original);
    assert_eq!(patch.replacement(), updated);
    assert_eq!(logical(&mut editor), image);
    assert_eq!(editor.document().generation(), 0);

    editor.apply_assembly_patch(&patch).unwrap();
    let mut changed = image.clone();
    changed[0x200..0x206].copy_from_slice(&updated);
    assert_eq!(logical(&mut editor), changed);
    assert_eq!(editor.cursor(), FileOffset::new(0x206));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), image);
    assert!(!editor.document_mut().undo().unwrap());
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(&mut editor), changed);
}

#[test]
fn hiew_decode_seeds_avx_stores_in_architectural_operand_order() {
    // These are LLVM-assembled store variants in the registered HIEW AVX memory fixture.
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let address = if mode == DecodeMode::X86_32 {
            "[eax+ecx*4+0x20]"
        } else {
            "[rax+rcx*4+0x20]"
        };
        for (opcode, vex, mnemonic, data, mask) in [
            (0x2e, 0x61, "vmaskmovps", "xmm2", "xmm3"),
            (0x2e, 0x65, "vmaskmovps", "ymm2", "ymm3"),
            (0x2f, 0x61, "vmaskmovpd", "xmm2", "xmm3"),
            (0x2f, 0x65, "vmaskmovpd", "ymm2", "ymm3"),
        ] {
            let original = [0xc4, 0xe2, vex, opcode, 0x54, 0x88, 0x20, 0xcc];
            let mut editor = raw(&original, mode, false).with_hiew_x86_decode();
            editor.dispatch(Command::BeginEdit).unwrap();
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(
                rows[0].instruction.text,
                format!("{mnemonic} {address},{data},{mask}")
            );
            let (_, seeded) = editor.assembly_site().unwrap();
            assert_eq!(seeded.text, format!("{mnemonic} {address},{mask},{data}"));
            let patch = editor
                .preview_assembly_patch(
                    &seeded.text,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve,
                )
                .unwrap();
            assert_eq!(patch.original(), &original[..7]);
            assert_eq!(patch.replacement(), &original[..7]);
            editor.apply_assembly_patch(&patch).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(7));
            assert_eq!(logical(&mut editor), original);
            assert!(!editor.document().is_dirty());
            assert!(!editor.document_mut().undo().unwrap());
        }
    }
}

#[test]
fn x86_code_patch_can_retain_the_stored_ignored_vex_length_bit() {
    let cases: &[(&[u8], &[u8], &str, &str)] = &[
        (
            &[0xc5, 0xee, 0x58, 0xcb],
            &[0xc5, 0xea, 0x58, 0xcb],
            "vaddss xmm1,xmm2,xmm3",
            "vaddss xmm1,xmm2,xmm4",
        ),
        (
            &[0xc4, 0xe1, 0x6e, 0x51, 0x4c, 0xb3, 0xe0],
            &[0xc5, 0xea, 0x51, 0x4c, 0xb3, 0xe0],
            "vsqrtss xmm1,xmm2,[{base}+{index}*4-0x20]",
            "vsqrtss xmm1,xmm2,[{base}+{index}*4-0x21]",
        ),
        (
            &[0xc4, 0xe2, 0xed, 0x99, 0xcb],
            &[0xc4, 0xe2, 0xe9, 0x99, 0xcb],
            "vfmadd132sd xmm1,xmm2,xmm3",
            "vfmadd132sd xmm1,xmm2,xmm4",
        ),
    ];
    for (mode, base, index) in [
        (DecodeMode::X86_32, "ebx", "esi"),
        (DecodeMode::X86_64, "rbx", "rsi"),
    ] {
        for &(stored, canonical, source, changed) in cases {
            let source = source.replace("{base}", base).replace("{index}", index);
            let changed = changed.replace("{base}", base).replace("{index}", index);
            let mut original = stored.to_vec();
            original.extend_from_slice(&[0x90, 0xcc]);
            let mut editor = raw(&original, mode, false).with_hiew_x86_decode();
            editor.dispatch(Command::BeginEdit).unwrap();
            let (_, seeded) = editor.assembly_site().unwrap();
            assert_eq!(seeded.text, source);

            let ordinary = editor.assemble_at_cursor(&source).unwrap();
            assert_eq!(ordinary[0], canonical);
            assert!(!ordinary.iter().any(|candidate| candidate == stored));
            assert_eq!(
                editor.assemble_search_instruction(&source, mode).unwrap(),
                ordinary
            );
            let patch_choices = editor.assemble_patch_candidates(&source).unwrap();
            assert_eq!(patch_choices[0], stored);
            assert_eq!(&patch_choices[1..], ordinary);
            assert_eq!(
                editor.assemble_patch_candidates(&changed).unwrap(),
                editor.assemble_at_cursor(&changed).unwrap()
            );

            let patch = editor
                .preview_assembly_patch(
                    &source,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve,
                )
                .unwrap();
            assert_eq!(patch.original(), stored);
            assert_eq!(patch.replacement(), stored);
            editor.apply_assembly_patch(&patch).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(stored.len() as u64));
            assert_eq!(logical(&mut editor), original);
            assert_eq!(editor.document().generation(), 0);
            assert!(!editor.document().is_dirty());
            assert!(!editor.document_mut().undo().unwrap());
        }
    }
}

#[test]
fn hiew_decode_seeds_comparison_predicates_and_mask_destination_width() {
    use DecodeMode::{X86_16, X86_32, X86_64};

    let cases: &[(DecodeMode, &[u8], &str)] = &[
        (X86_16, &[0x0f, 0xc2, 0xca, 0x05], "cmpnltps xmm1,xmm2"),
        (X86_16, &[0x0f, 0xc2, 0xca, 0xfd], "cmpps xmm1,xmm2,0FD"),
        (
            X86_32,
            &[0xc5, 0xe8, 0xc2, 0xcb, 0x3d],
            "vcmpps xmm1,xmm2,xmm3,0x3d",
        ),
        (
            X86_64,
            &[0xc5, 0xe8, 0xc2, 0xcb, 0x1d],
            "vcmpge_oqps xmm1,xmm2,xmm3",
        ),
        (
            X86_64,
            &[0xc5, 0xeb, 0xc2, 0x0d, 0xfb, 0xff, 0xff, 0xff, 0x1f],
            "vcmptrue_ussd xmm1,xmm2,[000000004]",
        ),
        (
            X86_64,
            &[0xc5, 0xeb, 0xc2, 0x0d, 0xfb, 0xff, 0xff, 0xff, 0xbf],
            "vcmpsd xmm1,xmm2,[000000004],0xbf",
        ),
        (
            X86_64,
            &[0xc4, 0xe1, 0x78, 0x50, 0xca],
            "vmovmskps ecx,xmm2",
        ),
        (
            X86_64,
            &[0xc4, 0xe1, 0xf8, 0x50, 0xca],
            "vmovmskps rcx,xmm2",
        ),
        (
            X86_64,
            &[0xc4, 0xe1, 0x7d, 0x50, 0xca],
            "vmovmskpd ecx,ymm2",
        ),
        (
            X86_64,
            &[0xc4, 0xe1, 0xfd, 0x50, 0xca],
            "vmovmskpd rcx,ymm2",
        ),
    ];
    for &(mode, bytes, source) in cases {
        let mut original = bytes.to_vec();
        original.extend_from_slice(&[0x90, 0xcc]);
        let mut editor = raw(&original, mode, false).with_hiew_x86_decode();
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, seeded) = editor.assembly_site().unwrap();
        // The row of a legacy instruction pads its mnemonic.
        let words: Vec<_> = seeded.text.split_whitespace().collect();
        assert_eq!(words.join(" "), source);
        let candidates = editor.assemble_at_cursor(&seeded.text).unwrap();
        assert!(candidates.iter().any(|candidate| candidate == bytes));
        let patch = editor
            .preview_assembly_patch(
                &seeded.text,
                0,
                AssemblySpan::CurrentInstruction,
                AssemblyPadding::Preserve,
            )
            .unwrap();
        assert_eq!(patch.replacement(), bytes);
        editor.apply_assembly_patch(&patch).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(bytes.len() as u64));
        assert_eq!(logical(&mut editor), original);
        assert!(!editor.document().is_dirty());
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn x86_widening_and_padding_are_explicit_and_preserve_neighboring_bytes() {
    let original = [0x90, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc];
    let mut editor = raw(&original, DecodeMode::X86_32, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    for (span, candidate) in [
        (AssemblySpan::Explicit(0), 0),
        (AssemblySpan::Explicit(4), 0),
        (AssemblySpan::Explicit(8), 0),
        (AssemblySpan::Explicit(6), 99),
    ] {
        assert!(
            editor
                .preview_assembly_patch("jmp 10", candidate, span, AssemblyPadding::Nop)
                .is_err()
        );
    }
    let patch = editor
        .preview_assembly_patch("jmp 10", 0, AssemblySpan::Explicit(6), AssemblyPadding::Nop)
        .unwrap();
    assert_eq!(patch.original(), &original[..6]);
    assert_eq!(patch.replacement(), [0xe9, 0x0b, 0, 0, 0, 0x90]);
    assert_eq!(logical(&mut editor), original);
    editor.apply_assembly_patch(&patch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(6));
    assert_eq!(logical(&mut editor), [0xe9, 0x0b, 0, 0, 0, 0x90, 0xcc]);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(editor.document_mut().redo().unwrap());
}

#[test]
fn aarch64_assembly_seed_preserves_decimal_operands_and_original_bytes() {
    for (bytes, source) in [
        ([0xff, 0xfb, 0xbf, 0xf8], "rprfm #63t, xzr, [sp]"),
        ([0x18, 0x68, 0xa2, 0xf8], "rprfm #16t, x2, [x0]"),
        ([0x83, 0xfc, 0xc1, 0x11], "smax w3, w4, #127t"),
        ([0xff, 0x03, 0xc2, 0x91], "smax xzr, xzr, #-128t"),
        ([0x41, 0xfc, 0xcf, 0x11], "umin w1, w2, #255t"),
        ([0xdf, 0x4f, 0x03, 0xd5], "msr daifset, #15t"),
        ([0x7f, 0x4a, 0x00, 0xd5], "msr uao, #10t"),
    ] {
        let mut editor = raw(&bytes, DecodeMode::Aarch64, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, seeded) = editor.assembly_site().unwrap();
        assert_eq!(seeded.text, source);
        assert_eq!(editor.assemble_at_cursor(&seeded.text).unwrap(), [bytes]);
        assert_eq!(logical(&mut editor), bytes);
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn aarch64_simd_byte_and_halfword_assembly_seeds_round_trip_from_decode() {
    let mut corpus = include_str!("../../../../tests/fixtures/aarch64-assembly.tsv").lines();
    assert!(
        corpus.any(|line| line == "# Single-register SIMD byte and halfword memory transfers.")
    );
    let mut count = 0;
    for row in corpus.take_while(|line| !line.starts_with('#')) {
        let (_, columns) = row.split_once('\t').unwrap();
        let (word, _) = columns.split_once('\t').unwrap();
        let bytes = u32::from_str_radix(word, 16).unwrap().to_be_bytes();
        let mut editor = raw(&bytes, DecodeMode::Aarch64, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, seeded) = editor.assembly_site().unwrap();
        assert_eq!(
            editor.assemble_at_cursor(&seeded.text).unwrap(),
            [bytes],
            "{row} seeded as {}",
            seeded.text,
        );
        assert_eq!(logical(&mut editor), bytes);
        assert_eq!(editor.document().generation(), 0);
        count += 1;
    }
    assert_eq!(count, 76);
}

#[test]
fn aarch64_simd_halfword_patch_applies_and_undoes_one_word() {
    let original = [0x08, 0x79, 0x69, 0x3c, 0xc0, 0x03, 0x5f, 0xd6];
    let mut editor = raw(&original, DecodeMode::Aarch64, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let preview = |editor: &mut Editor<MemorySource>, text| {
        editor.preview_assembly_patch(
            text,
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
    };
    assert!(preview(&mut editor, "str h31, [sp, x0, lsl #2]").is_err());
    let patch = preview(&mut editor, "str h31, [sp], #-2").unwrap();
    assert_eq!(patch.original(), &original[..4]);
    assert_eq!(patch.replacement(), [0xff, 0xe7, 0x1f, 0x7c]);
    assert_eq!(logical(&mut editor), original);
    assert_eq!(editor.document().generation(), 0);
    editor.apply_assembly_patch(&patch).unwrap();
    assert_eq!(
        logical(&mut editor),
        [0xff, 0xe7, 0x1f, 0x7c, 0xc0, 0x03, 0x5f, 0xd6]
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document_mut().undo().unwrap());
}

#[test]
fn aarch64_assembly_seed_preserves_atomic_ordering_and_operands() {
    for (bytes, source) in [
        ([0xff, 0x03, 0xff, 0xf8], "ldaddal xzr, xzr, [sp]"),
        ([0xfe, 0x13, 0xf3, 0x19], "ldclrpal x30, x19, [sp]"),
        ([0xfe, 0xff, 0xdc, 0x49], "caspalt x28, x29, x30, xzr, [sp]"),
        ([0xff, 0x07, 0x7e, 0x59], "sttaddl x30, [sp]"),
    ] {
        let mut editor = raw(&bytes, DecodeMode::Aarch64, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, seeded) = editor.assembly_site().unwrap();
        assert_eq!(seeded.text, source);
        assert_eq!(editor.assemble_at_cursor(&seeded.text).unwrap(), [bytes]);
        assert_eq!(logical(&mut editor), bytes);
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn aarch64_scalar_float_assembly_seeds_round_trip_from_decode() {
    for (bytes, source) in [
        ([0x1a, 0xf4, 0xff, 0x1e], "fccmpe h0, h31, #0xa, nv"),
        ([0x1f, 0x10, 0xe8, 0x1e], "fmov h31, #0.125"),
        ([0xf8, 0x23, 0xe0, 0x1e], "fcmpe h31, #0.0"),
        ([0x13, 0x2c, 0xdf, 0x1f], "fmadd h19, h0, h31, h11"),
        ([0x73, 0x81, 0xc2, 0x1e], "scvtf h19, w11, #0x20"),
        ([0x9f, 0x00, 0x3c, 0x9e], "scvtf s31, d4"),
        ([0xdf, 0x03, 0xaf, 0x9e], "fmov v31.d[1], x30"),
        ([0xff, 0x03, 0x7e, 0x1e], "fjcvtzs wzr, d31"),
    ] {
        let mut editor = raw(&bytes, DecodeMode::Aarch64, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, seeded) = editor.assembly_site().unwrap();
        assert_eq!(seeded.text, source);
        assert_eq!(editor.assemble_at_cursor(&seeded.text).unwrap(), [bytes]);
        assert_eq!(logical(&mut editor), bytes);
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn aarch64_advanced_simd_assembly_seeds_round_trip_from_decode() {
    for (bytes, source) in [
        ([0x3d, 0x07, 0x15, 0x4e], "dup v29.16b, v25.b[10]"),
        ([0xdf, 0x1f, 0x18, 0x4e], "mov v31.d[1], x30"),
        (
            [0xc0, 0x63, 0x01, 0x4e],
            "tbl v0.16b, {v30.16b, v31.16b, v0.16b, v1.16b}, v1.16b",
        ),
        ([0xe0, 0x37, 0xf1, 0x4e], "cmgt v0.2d, v31.2d, v17.2d"),
        ([0x20, 0xaa, 0xe0, 0x5e], "cmlt d0, d17, #0x0"),
        ([0x20, 0x3a, 0xb0, 0x4e], "saddlv d0, v17.4s"),
        ([0x20, 0xda, 0x30, 0x5e], "faddp h0, v17.2h"),
        ([0x20, 0xde, 0xff, 0x4e], "famax v0.2d, v17.2d, v31.2d"),
        ([0x20, 0xea, 0xf8, 0x5e], "fcmlt h0, h17, #0.0"),
        ([0x1f, 0xfc, 0x02, 0x0f], "fmov v31.4h, #0.125"),
        ([0x20, 0x6a, 0x21, 0x4e], "fcvtn2 v0.8h, v17.4s"),
        ([0x20, 0x42, 0x63, 0x1e], "bfcvt h0, s17"),
        ([0x00, 0xd4, 0x04, 0x0f], "movi v0.2s, #0x80, msl #16t"),
        ([0x1f, 0x8c, 0x50, 0xce], "sm3tt2b v31.4s, v0.4s, v16.s[0]"),
        (
            [0x1c, 0xee, 0x37, 0x45],
            "aesdimc { z28.b - z31.b }, { z28.b - z31.b }, z16.q[2]",
        ),
        ([0x1f, 0xe4, 0xf0, 0x64], "fmmla z31.d, z0.d, z16.d"),
        ([0xe0, 0x37, 0xa0, 0x04], "xar z0.d, z0.d, z31.d, #64t"),
        ([0xa3, 0x3b, 0x79, 0x4f], "sqdmlal2 v3.4s, v29.8h, v9.h[7]"),
        ([0xa3, 0x9b, 0x69, 0x0f], "fdot v3.2s, v29.4h, v9.2h[3]"),
        (
            [0xa3, 0x8b, 0x79, 0x6f],
            "fmlalltt v3.4s, v29.16b, v1.b[15]",
        ),
        ([0x20, 0xf6, 0x5f, 0x4e], "fcvtn v0.16b, v17.8h, v31.8h"),
        ([0x20, 0xfe, 0x40, 0x4f], "fcvtzs v0.2d, v17.2d, #0x40"),
        ([0x20, 0x2a, 0xa0, 0x0e], "saddlp v0.1d, v17.2s"),
        ([0x20, 0xe2, 0xff, 0x4e], "pmull2 v0.1q, v17.2d, v31.2d"),
        ([0x20, 0x9e, 0x20, 0x4f], "sqrshrn2 v0.4s, v17.2d, #0x20"),
        ([0x20, 0x06, 0x40, 0x5f], "sshr d0, d17, #0x40"),
        (
            [0xff, 0x2f, 0xdf, 0x4c],
            "ld1 {v31.2d, v0.2d, v1.2d, v2.2d}, [sp], #0x40",
        ),
        (
            [0xfe, 0x3f, 0xdf, 0x4d],
            "ld3 {v30.b, v31.b, v0.b}[15], [sp], #0x3",
        ),
        (
            [0x1f, 0x8f, 0x9f, 0x4c],
            "st2 {v31.2d, v0.2d}, [x24], #0x20",
        ),
        (
            [0x1f, 0xef, 0xff, 0x0d],
            "ld4r {v31.1d, v0.1d, v1.1d, v2.1d}, [x24], #0x20",
        ),
    ] {
        let mut editor = raw(&bytes, DecodeMode::Aarch64, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let (_, seeded) = editor.assembly_site().unwrap();
        assert_eq!(seeded.text, source);
        let patch = editor
            .preview_assembly_patch(
                &seeded.text,
                0,
                AssemblySpan::CurrentInstruction,
                AssemblyPadding::Preserve,
            )
            .unwrap();
        assert_eq!(patch.original(), bytes);
        assert_eq!(patch.replacement(), bytes);
        assert_eq!(logical(&mut editor), bytes);
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn aarch64_simd_integer_patch_applies_and_undoes_one_word() {
    let original = [0x1f, 0x20, 0x03, 0xd5, 0xc0, 0x03, 0x5f, 0xd6];
    let mut editor = raw(&original, DecodeMode::Aarch64, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let preview = |editor: &mut Editor<MemorySource>, text| {
        editor.preview_assembly_patch(
            text,
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
    };
    assert!(preview(&mut editor, "addv s0, v17.2s").is_err());
    assert!(preview(&mut editor, "sshr d0, d17, #65t").is_err());
    let patch = preview(&mut editor, "saddlp v0.1d, v17.2s").unwrap();
    assert_eq!(patch.original(), &original[..4]);
    assert_eq!(patch.replacement(), [0x20, 0x2a, 0xa0, 0x0e]);
    assert_eq!(logical(&mut editor), original);
    assert_eq!(editor.document().generation(), 0);
    editor.apply_assembly_patch(&patch).unwrap();
    assert_eq!(
        logical(&mut editor),
        [0x20, 0x2a, 0xa0, 0x0e, 0xc0, 0x03, 0x5f, 0xd6],
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document_mut().undo().unwrap());
}

#[test]
fn arm64_patch_uses_fixed_width_nops_and_refuses_an_unmapped_span() {
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    let mut original = arm64_elf(true);
    original.extend_from_slice(&[0x55; 8]);
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let branch = format!("b .{:x}", ARM64_BASE + 0x18);
    assert!(
        editor
            .preview_assembly_patch(&branch, 0, AssemblySpan::Explicit(7), AssemblyPadding::Nop)
            .is_err()
    );
    let patch = editor
        .preview_assembly_patch(&branch, 0, AssemblySpan::Explicit(8), AssemblyPadding::Nop)
        .unwrap();
    assert_eq!(patch.replacement(), [6, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5]);
    editor.apply_assembly_patch(&patch).unwrap();
    let start = ARM64_CODE_OFFSET as usize;
    let logical_bytes = logical(&mut editor);
    assert_eq!(&logical_bytes[start..start + 8], patch.replacement());
    assert_eq!(&logical_bytes[start + 8..], &original[start + 8..]);
    assert_eq!(editor.cursor().get(), ARM64_CODE_OFFSET + 8);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    editor
        .dispatch(Command::Goto(FileOffset::new(ARM64_CODE_OFFSET + 0x3c)))
        .unwrap();
    assert!(
        editor
            .preview_assembly_patch("nop", 0, AssemblySpan::Explicit(8), AssemblyPadding::Nop)
            .is_err()
    );
    assert!(editor.document_mut().redo().unwrap());
}

#[test]
fn review_is_bound_to_the_edit_session_cursor_bytes_and_profile() {
    let original = [0xcc, 0xcc, 0xcc];
    let mut editor = raw(&original, DecodeMode::X86_32, false);
    let mut other = raw(&original, DecodeMode::X86_32, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    other.dispatch(Command::BeginEdit).unwrap();
    let patch = editor
        .preview_assembly_patch(
            "nop",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    assert!(other.apply_assembly_patch(&patch).is_err());
    assert_eq!(logical(&mut other), original);
    editor.dispatch(Command::Move(1)).unwrap();
    assert!(editor.apply_assembly_patch(&patch).is_err());
    editor.dispatch(Command::Move(-1)).unwrap();
    editor
        .dispatch(Command::SetEndian(Some(Endian::Big)))
        .unwrap();
    assert!(editor.apply_assembly_patch(&patch).is_err());
    editor.dispatch(Command::SetEndian(None)).unwrap();

    editor.dispatch(Command::DiscardEdit).unwrap();
    assert!(matches!(
        editor.apply_assembly_patch(&patch),
        Err(Error::NotEditing)
    ));
    editor.dispatch(Command::BeginEdit).unwrap();
    assert!(editor.apply_assembly_patch(&patch).is_err());
    let patch = editor
        .preview_assembly_patch(
            "nop",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(2), &[2])
        .unwrap();
    editor.dispatch(Command::Undo).unwrap();
    assert!(editor.apply_assembly_patch(&patch).is_err());
    assert_eq!(logical(&mut editor), original);
    assert!(editor.document_mut().redo().unwrap());

    let mut read_only = raw(&original, DecodeMode::X86_32, true);
    assert!(matches!(
        read_only.preview_assembly_patch(
            "nop",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        ),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        read_only.apply_assembly_patch(&patch),
        Err(Error::ReadOnly)
    ));
}

#[test]
fn encoding_selection_previews_each_candidate_before_commit() {
    let original = [0xcc; 6];
    let mut editor = raw(&original, DecodeMode::X86_32, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let first = editor
        .preview_assembly_patch(
            "nop",
            0,
            AssemblySpan::Explicit(3),
            AssemblyPadding::Preserve,
        )
        .unwrap();
    let second = editor
        .preview_assembly_patch(
            "nop",
            2,
            AssemblySpan::Explicit(3),
            AssemblyPadding::Preserve,
        )
        .unwrap();
    assert_eq!(first.replacement(), [0x90]);
    assert_eq!(second.replacement(), [0x0f, 0x1f, 0x00]);
    assert_eq!(logical(&mut editor), original);
    assert_eq!(editor.cursor(), FileOffset::new(0));
    editor.apply_assembly_patch(&second).unwrap();
    assert_eq!(logical(&mut editor), [0x0f, 0x1f, 0x00, 0xcc, 0xcc, 0xcc]);
    assert!(editor.apply_assembly_patch(&first).is_err());
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
}

#[test]
fn recording_replays_only_the_committed_encoding_and_checks_the_reviewed_tail() {
    let original = [0xcc; 8];
    let mut editor = raw(&original, DecodeMode::X86_32, false);
    editor.begin_recording().unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let _canceled = editor
        .preview_assembly_patch("nop", 0, AssemblySpan::Explicit(5), AssemblyPadding::Nop)
        .unwrap();
    let accepted = editor
        .preview_assembly_patch(
            "nop",
            2,
            AssemblySpan::Explicit(5),
            AssemblyPadding::Preserve,
        )
        .unwrap();
    editor.apply_assembly_patch(&accepted).unwrap();
    let recording = editor.finish_recording().unwrap();
    let script = CommandScript::decode(&serde_json::to_vec(&recording).unwrap()).unwrap();
    let [begin, replay]: [_; 2] = script.prepare().unwrap().try_into().unwrap();
    assert_eq!(begin, Command::BeginEdit);
    assert_eq!(replay.id(), "edit.replay-assembly");

    let mut copy = raw(&original, DecodeMode::X86_32, false);
    copy.dispatch(begin).unwrap();
    copy.dispatch(replay).unwrap();
    let patched = [0x0f, 0x1f, 0, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc];
    assert_eq!(logical(&mut copy), patched);
    assert_eq!(copy.cursor().get(), 3);
    copy.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut copy), original);
    assert!(!copy.document_mut().undo().unwrap());
    copy.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(&mut copy), patched);

    let mut changed_tail = original;
    changed_tail[4] = 0xff;
    for (bytes, mode, base, cursor) in [
        (changed_tail, DecodeMode::X86_32, 0x1000, 0),
        (original, DecodeMode::X86_64, 0x1000, 0),
        (original, DecodeMode::X86_32, 0x2000, 0),
        (original, DecodeMode::X86_32, 0x1000, 1),
    ] {
        let mut copy = raw(&bytes, mode, false);
        copy.dispatch(Command::SetRawBase(VirtualAddress::new(base)))
            .unwrap();
        copy.dispatch(Command::Goto(FileOffset::new(cursor)))
            .unwrap();
        copy.dispatch(begin).unwrap();
        assert!(copy.dispatch(replay).is_err());
        assert_eq!(copy.cursor().get(), cursor);
        assert_eq!(copy.document().generation(), 0);
        assert_eq!(logical(&mut copy), bytes);
        assert!(copy.is_editing());
        assert!(!copy.document_mut().undo().unwrap());
    }

    let mut read_only = raw(&original, DecodeMode::X86_32, true);
    assert!(matches!(read_only.dispatch(replay), Err(Error::ReadOnly)));
}

#[test]
fn invalid_aarch64_bitfield_keeps_pending_assembly_and_undo_state() {
    let original = [0xc0, 3, 0x5f, 0xd6, 0xc0, 3, 0x5f, 0xd6];
    let mut editor = raw(&original, DecodeMode::Aarch64, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let patch = editor
        .preview_assembly_patch(
            "cset x4, vs",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
    let pending = [0xe4, 0x77, 0x9f, 0x9a, 0xc0, 3, 0x5f, 0xd6];
    assert_eq!(logical(&mut editor), pending);
    let generation = editor.document().generation();
    assert!(matches!(
        editor.preview_assembly_patch(
            "ubfx w0, w1, #0x1f, #2",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        ),
        Err(Error::Assembly(crate::assembly::AssemblyError::OutOfRange(
            _
        )))
    ));
    assert!(editor.is_editing());
    assert_eq!(editor.cursor(), FileOffset::new(4));
    assert_eq!(editor.document().generation(), generation);
    assert_eq!(logical(&mut editor), pending);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document_mut().undo().unwrap());
}

#[test]
fn direct_nop_records_only_its_outer_command() {
    let mut editor = raw(&[0x89, 0xc3, 0xcc], DecodeMode::X86_32, false);
    editor.begin_recording().unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::NopInstruction).unwrap();
    assert_eq!(
        editor.finish_recording().unwrap().prepare().unwrap(),
        [Command::BeginEdit, Command::NopInstruction]
    );
    assert_eq!(logical(&mut editor), [0x90, 0x90, 0xcc]);
}

#[test]
fn selected_span_cannot_hide_an_overlapping_mapping() {
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    for (second_file, second_address) in [
        (ARM64_CODE_OFFSET + 8, ARM64_BASE + 0x1008),
        (ARM64_CODE_OFFSET + 0x30, ARM64_BASE + 8),
    ] {
        let mut original = arm64_elf(false);
        original[56..58].copy_from_slice(&2_u16.to_le_bytes());
        // Each image aliases interior bytes in one direction of translation.
        original[120..124].copy_from_slice(&1_u32.to_le_bytes());
        for (at, word) in [
            (128, second_file),
            (136, second_address),
            (152, 4),
            (160, 4),
            (168, 4),
        ] {
            original[at..at + 8].copy_from_slice(&word.to_le_bytes());
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
        editor.dispatch(Command::GotoEntry).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        assert!(
            editor
                .preview_assembly_patch(
                    "nop",
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve
                )
                .is_ok()
        );
        assert!(
            editor
                .preview_assembly_patch("nop", 0, AssemblySpan::Explicit(16), AssemblyPadding::Nop)
                .is_err()
        );
        assert_eq!(logical(&mut editor), original);
        assert!(!editor.document_mut().undo().unwrap());
    }
}

#[test]
fn refused_previews_preserve_a_marked_transaction_and_both_history_directions() {
    for (mode, sources) in [
        (
            DecodeMode::X86_32,
            &[
                "mov eax,",
                "add [eax],1",
                "jmp @missing",
                "mov rax,rbx",
                "jmps 1082",
            ][..],
        ),
        (
            DecodeMode::Aarch64,
            &[
                "add x0,",
                "b @missing",
                "b 1001",
                "b 8001000",
                "movk w0, #1, lsl #20",
            ],
        ),
    ] {
        let mut original = vec![0xcc; 16];
        if mode == DecodeMode::Aarch64 {
            original = [0xc0, 0x03, 0x5f, 0xd6].repeat(4);
        }
        let mut editor = raw(&original, mode, false);
        editor.dispatch(Command::SelectWholeBlock).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        let selection = editor.block_selection().unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(12), &[0x41])
            .unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(13), &[0x42])
            .unwrap();
        assert!(editor.document_mut().undo().unwrap());
        let mut pending = original.clone();
        pending[12] = 0x41;
        let generation = editor.document().generation();
        let mut reject = |source, index, span| {
            assert!(
                editor
                    .preview_assembly_patch(source, index, span, AssemblyPadding::Preserve)
                    .is_err(),
                "{mode}: {source} candidate {index}"
            );
            assert_eq!(logical(&mut editor), pending);
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.block_selection(), Some(selection));
            assert_eq!(editor.document().generation(), generation);
            assert!(editor.document().is_dirty());
            assert!(editor.is_editing());
        };
        for source in sources {
            reject(*source, 0, AssemblySpan::CurrentInstruction);
        }
        reject("nop", usize::MAX, AssemblySpan::CurrentInstruction);
        reject("nop", 0, AssemblySpan::Explicit(0));
        assert!(editor.document_mut().redo().unwrap());
        pending[13] = 0x42;
        assert_eq!(logical(&mut editor), pending);
        assert!(!editor.document_mut().redo().unwrap());
        assert!(editor.document_mut().undo().unwrap());
        assert!(editor.document_mut().undo().unwrap());
        assert_eq!(logical(&mut editor), original);
        assert!(!editor.document_mut().undo().unwrap());
    }
}

#[test]
fn relative_patch_boundaries_use_the_reviewed_pc() {
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let mut editor = raw(&[0x66, 0x90, 0xcc], mode, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        for (source, expected) in [("jmps .f82", 0x80), ("jmps 81", 0x7f)] {
            let patch = editor
                .preview_assembly_patch(
                    source,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve,
                )
                .unwrap();
            assert_eq!(patch.replacement(), [0xeb, expected]);
        }
        for source in ["jmps .f81", "jmps 82"] {
            assert!(
                editor
                    .preview_assembly_patch(
                        source,
                        0,
                        AssemblySpan::CurrentInstruction,
                        AssemblyPadding::Preserve
                    )
                    .is_err()
            );
        }
        assert_eq!(editor.document().generation(), 0);
    }
    let mut editor = raw(&[0xc0, 3, 0x5f, 0xd6], DecodeMode::Aarch64, false);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x9001000)))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    // Signed imm26 in words, relative to the current instruction.
    for (source, expected) in [("b .1001000", 0x1600_0000u32), ("b .11000ffc", 0x15ff_ffff)] {
        let patch = editor
            .preview_assembly_patch(
                source,
                0,
                AssemblySpan::CurrentInstruction,
                AssemblyPadding::Preserve,
            )
            .unwrap();
        assert_eq!(patch.replacement(), expected.to_le_bytes());
    }
    for source in ["b .1000ffc", "b .11001000", "b .9001002"] {
        assert!(
            editor
                .preview_assembly_patch(
                    source,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve
                )
                .is_err()
        );
    }
    assert_eq!(editor.document().generation(), 0);
}

/// The first instructions of each opcode with several ModR/M bytes and prefixes.
fn instruction_samples() -> Vec<u8> {
    let mut data = Vec::new();
    for prefix in [
        &[][..],
        &[0x66],
        &[0x67],
        &[0xf2],
        &[0xf3],
        &[0xf0],
        &[0x3e],
        &[0x48],
    ] {
        for escape in [&[][..], &[0x0f]] {
            for opcode in 0..=255 {
                for modrm in [0x05, 0x4d, 0xc1, 0xe8] {
                    let mut bytes = [prefix, escape, &[opcode, modrm]].concat();
                    bytes.extend([0x24, 0x10, 0x20, 0x00, 0x01, 0x02, 0x03, 0x04]);
                    bytes.resize(SAMPLE, 0x90);
                    data.extend(bytes);
                }
            }
        }
    }
    // Negative numbers, such as `and rsp,-10` and `cmp rax,-1000`.
    for prefix in [&[][..], &[0x66], &[0x48]] {
        for opcode in 0..=255 {
            for modrm in [0xe4, 0x4d] {
                let mut bytes = [prefix, &[opcode, modrm, 0xf0]].concat();
                bytes.resize(SAMPLE, 0xff);
                data.extend(bytes);
            }
        }
    }
    data.extend([0x48, 0x3d, 0x00, 0xf0]);
    data.resize(data.len().next_multiple_of(SAMPLE), 0xff);
    data
}

const SAMPLE: usize = 24;

#[test]
fn the_text_of_every_instruction_gives_its_stored_bytes() {
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let data = instruction_samples();
        let mut editor = raw(&data, mode, false).with_hiew_x86_decode();
        editor.dispatch(Command::BeginEdit).unwrap();
        let (mut decoded, mut constants) = (0, 0);
        for at in (0..data.len()).step_by(SAMPLE) {
            editor
                .dispatch(Command::Goto(FileOffset::new(at as u64)))
                .unwrap();
            let (_, site) = editor.assembly_site().unwrap();
            if site.text.is_empty() {
                continue;
            }
            decoded += 1;
            assert!(!site.text.contains(" short "), "{mode} {}", site.text);
            let choices = editor.assemble_patch_candidates(&site.text).unwrap();
            assert_eq!(choices[0], site.bytes(), "{mode} {}", site.text);
            // The assembler reads the constant as the processor does.
            let operand = |bytes: &[u8]| {
                decode_one(bytes, site.address, mode, Endian::Little)
                    .filter(|instruction| instruction.status == DecodeStatus::Decoded)
                    .map(|instruction| last_operand(&instruction).to_owned())
            };
            // The text of these does not show the size of the operand.
            let unsized_text = ["push ", "call ", "j", "loop", "xbegin "]
                .iter()
                .any(|name| site.text.starts_with(name));
            if site.x86_immediate_bytes != 0
                && !unsized_text
                && let Some(stored) = operand(site.bytes())
                && let Ok(encodings) = editor.assemble_at_cursor(&site.text)
            {
                constants += 1;
                assert!(
                    encodings
                        .iter()
                        .any(|bytes| operand(bytes).as_ref() == Some(&stored)),
                    "{mode} {:02X?} {} {:02X?}",
                    site.bytes(),
                    site.text,
                    encodings
                );
            }
        }
        assert!(decoded > 5000, "{mode} {decoded}");
        assert!(constants > 500, "{mode} {constants}");
    }
}

/// The instruction of `bytes` for the processor and in the listing. The first
/// one is without prefixes that change nothing else.
fn readings(bytes: &[u8], address: VirtualAddress, mode: DecodeMode) -> [String; 2] {
    const NO_EFFECT: [&str; 7] = [
        "data16",
        "data32",
        "data64",
        "addr16",
        "addr32",
        "bnd",
        "hint-taken",
    ];
    let [processor, listing] = [false, true].map(|hiew_x86| {
        let profile = InstructionProfile {
            mode,
            hiew_x86,
            cpu: None,
            arm_revision: None,
        };
        decode_in_profile(bytes, address, profile, Endian::Little)
            .map_or_else(String::new, |instruction| {
                instruction.text.as_str().to_owned()
            })
    });
    let words = processor
        .split(' ')
        .skip_while(|word| NO_EFFECT.contains(word));
    // Both names of the top of the x87 stack.
    let processor = words.collect::<Vec<_>>().join(" ");
    [processor.replace("st(0)", "st"), listing]
}

/// Texts of the listing that the assembler does not take.
const REFUSED: &[&str] = &[
    // HIEW's name of `int1`, and its words for a prefix.
    "#ICE1",
    "addr16",
    "addr32",
    "xacquire",
    "xrelease",
    // The listing calls PREFETCHW `prefetch`, and the manuals give this name
    // to another instruction, the `prefetch_exclusive` of the listing.
    "prefetch",
    "prefetch_exclusive",
    // `nop [address],eax`, a reserved opcode.
    "nop",
];

/// Branches and `push` of a number. The prefix 66 or 67 changes the size of the
/// instruction pointer or of the stack slot, and the listing shows only the
/// number, so another encoding has the same text, or none does.
const HIDDEN_SIZE: &[&str] = &[
    "call", "callf", "ja", "jbe", "jc", "jcxz", "jecxz", "jg", "jge", "jl", "jle", "jmp", "jmpf",
    "jmps", "jnc", "jno", "jnp", "jns", "jnz", "jo", "jp", "js", "jz", "loop", "loope", "loopne",
    "push",
];

/// The assembler without the rule that an unchanged text keeps its bytes.
#[test]
fn the_assembler_reads_the_text_of_the_listing() {
    let mut refused = BTreeSet::new();
    let mut different = Vec::new();
    let mut texts = 0;
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let data = instruction_samples();
        let mut editor = raw(&data, mode, false).with_hiew_x86_decode();
        editor.dispatch(Command::BeginEdit).unwrap();
        for at in (0..data.len()).step_by(SAMPLE) {
            editor
                .dispatch(Command::Goto(FileOffset::new(at as u64)))
                .unwrap();
            let (_, site) = editor.assembly_site().unwrap();
            let stored = readings(site.bytes(), site.address, mode);
            // The listing also has a text for bytes that no processor takes.
            let Some(name) = site.text.split_whitespace().next() else {
                continue;
            };
            if stored[0].starts_with('#') {
                continue;
            }
            texts += 1;
            let hidden_size = HIDDEN_SIZE.contains(&name)
                && site.bytes().iter().any(|byte| matches!(byte, 0x66 | 0x67));
            match editor.assemble_at_cursor(&site.text) {
                _ if hidden_size => {}
                Err(_) => {
                    refused.insert(name.to_owned());
                }
                Ok(encodings) => {
                    let read = readings(&encodings[0], site.address, mode);
                    // The listing also leaves out some prefixes, as in `rep ret`
                    // or in a string instruction with the prefix 67.
                    let prefixes = site
                        .bytes()
                        .iter()
                        .take_while(|byte| matches!(byte, 0x66 | 0x67 | 0xf0 | 0xf2 | 0xf3 | 0x3e));
                    let bare = &site.bytes()[prefixes.count()..];
                    if stored[0] != read[0]
                        && stored[1] != read[1]
                        && readings(bare, site.address, mode)[0] != read[0]
                    {
                        different.push(format!(
                            "{mode} {:02X?} {}: {:02X?} is {}",
                            site.bytes(),
                            site.text,
                            encodings[0],
                            read[0]
                        ));
                    }
                }
            }
        }
    }
    assert!(different.is_empty(), "{different:#?}");
    assert!(texts > 30_000, "{texts}");
    assert_eq!(
        refused,
        REFUSED.iter().map(|name| (*name).to_owned()).collect()
    );
}

fn last_operand(instruction: &DecodedInstruction) -> &str {
    let text = instruction.text.as_str();
    text.rsplit([',', ' ']).next().unwrap_or(text)
}

macro_rules! aarch64_fixtures {
    ($($name:literal)*) => {
        &[$(include_str!(concat!("../../../../tests/fixtures/aarch64-", $name, ".tsv"))),*]
    };
}

/// The fixtures of every group of AArch64 instructions. They are part of the
/// binary, because the tests also run on systems without the source.
const AARCH64_FIXTURES: &[&str] = aarch64_fixtures! {
    "advsimd-arrangements"
    "advsimd-immediates"
    "advsimd-multiply"
    "advsimd-structures"
    "assembly"
    "baseline-fields"
    "cmpbr"
    "control-fields"
    "crypto"
    "decode"
    "fp-fields"
    "fp8-conversions"
    "lsui-atomics"
    "lsui-pairs"
    "matrix-multiply"
    "memory-constraints"
    "mops"
    "mte"
    "ordered-memory"
    "pauth"
    "pc-relative"
    "pmu-gic"
    "pstate"
    "register-fields"
    "sme"
    "sme-lookup"
    "sve-compare-reduce"
    "sve-complex-add"
    "sve-contiguous"
    "sve-control"
    "sve-count"
    "sve-data-movement"
    "sve-float"
    "sve-fp-vector-multiply"
    "sve-gather-scatter"
    "sve-immediate-arithmetic"
    "sve-indexed"
    "sve-logical-address"
    "sve-permute"
    "sve-predicate"
    "sve-predicate-flow"
    "sve-prefetch-non-temporal"
    "sve-shift"
    "sve-structure-replicate"
    "sve-vector-multiply"
    "sve2-bitwise"
    "sve2-widening"
    "sys"
    "sysinstr128"
    "sysreg128"
    "system"
    "vector-lookup-and-match"
};

/// The words in the AArch64 fixtures.
fn aarch64_samples() -> Vec<u8> {
    let mut words = BTreeSet::new();
    for text in AARCH64_FIXTURES {
        for part in text.split(|letter: char| !letter.is_ascii_alphanumeric()) {
            if part.len() == 8
                && let Ok(word) = u32::from_str_radix(part, 16)
            {
                words.extend([word, word.swap_bytes()]);
            }
        }
    }
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

#[test]
fn the_text_of_every_aarch64_instruction_keeps_its_numbers() {
    let data = aarch64_samples();
    let mut editor = raw(&data, DecodeMode::Aarch64, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let mut assembled = 0;
    for at in (0..data.len()).step_by(4) {
        editor
            .dispatch(Command::Goto(FileOffset::new(at as u64)))
            .unwrap();
        let row = editor.code_rows(1).unwrap().remove(0).instruction;
        let (_, site) = editor.assembly_site().unwrap();
        if site.text.is_empty() {
            continue;
        }
        let choices = editor.assemble_patch_candidates(&site.text).unwrap();
        assert_eq!(choices[0], site.bytes(), "{}", site.text);
        // The assembler does not know every instruction of Decode.
        if let Ok(encodings) = editor.assemble_at_cursor(&site.text) {
            assembled += 1;
            let written = decode_one(
                &encodings[0],
                site.address,
                DecodeMode::Aarch64,
                Endian::Little,
            )
            .unwrap();
            assert_eq!(
                written.text,
                row.text,
                "{:02X?} {}",
                site.bytes(),
                site.text
            );
        }
    }
    assert!(assembled > 13_000, "{assembled}");
}

#[test]
fn a_changed_branch_target_assembles_in_the_text_of_the_row() {
    // Edit has file offsets in the rows and in the field. The file starts at
    // address 1000.
    for (stored, text, changed, expected) in [
        (
            &[0x74, 0x10][..],
            "jz           000000012",
            "jz 000000020",
            &[0x74, 0x1e][..],
        ),
        (
            &[0xeb, 0x12],
            "jmps         000000014",
            "jmps 000000020",
            &[0xeb, 0x1e],
        ),
        (
            &[0xe9, 0x2f, 0x12, 0, 0],
            "jmp          000001234",
            "jmp 000001235",
            &[0xe9, 0x30, 0x12, 0, 0],
        ),
        (
            &[0xe8, 0x2f, 0x12, 0, 0],
            "call         000001234",
            "call 000001235",
            &[0xe8, 0x30, 0x12, 0, 0],
        ),
    ] {
        let mut data = stored.to_vec();
        data.resize(0x2000, 0xcc);
        let mut editor = raw(&data, DecodeMode::X86_32, false).with_hiew_x86_decode();
        editor.dispatch(Command::BeginEdit).unwrap();
        assert_eq!(editor.assembly_site().unwrap().1.text, text);
        assert_eq!(
            editor.assemble_patch_candidates(changed).unwrap()[0],
            expected
        );
    }

    // A target below 10 has all nine digits too, unlike a memory operand.
    let mut editor = raw(
        &[0xeb, 0x03, 0xcc, 0xc3, 0x90, 0xc3],
        DecodeMode::X86_32,
        false,
    );
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0)))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    assert_eq!(
        editor.assembly_site().unwrap().1.text,
        "jmps         000000005"
    );
}

#[test]
fn a_longer_instruction_overwrites_the_bytes_that_follow() {
    let original = [0x90, 0x40, 0x41, 0x42, 0x43, 0x44];
    let mut editor = raw(&original, DecodeMode::X86_32, false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let preview = |editor: &mut Editor<_>, source: &str| {
        editor.preview_assembly_patch(
            source,
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
    };
    assert_eq!(preview(&mut editor, "nop").unwrap().following(), 0);
    let patch = preview(&mut editor, "jmp 10").unwrap();
    assert_eq!(patch.following(), 4);
    assert_eq!(patch.original(), &original[..5]);
    editor.apply_assembly_patch(&patch).unwrap();
    // The file keeps its size, and one Undo restores every byte.
    assert_eq!(logical(&mut editor), [0xe9, 0x0b, 0, 0, 0, 0x44]);
    assert_eq!(editor.cursor(), FileOffset::new(5));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document().is_dirty());
}

/// HIEW 8.63 writes all bytes of an instruction that is longer than the rest of
/// the file, and the file grows (H20-04).
#[test]
fn an_instruction_at_the_end_of_the_file_adds_its_bytes() {
    let original = [0x90, 0x90, 0x74, 0x05];
    let preview = |editor: &mut Editor<_>, source: &str, candidate, span| {
        editor.preview_assembly_patch(source, candidate, span, AssemblyPadding::Preserve)
    };
    let mut editor = raw(&original, DecodeMode::X86_16, false);
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let forms = editor.assemble_patch_candidates("jz 9").unwrap();
    let near = forms.iter().position(|form| form.len() == 4).unwrap();
    let patch = preview(&mut editor, "jz 9", near, AssemblySpan::CurrentInstruction).unwrap();
    assert_eq!((patch.original(), patch.following()), (&original[2..], 0));
    assert_eq!((patch.added(), patch.result()), (2, forms[near].clone()));
    assert_eq!(logical(&mut editor), original);
    editor.apply_assembly_patch(&patch).unwrap();
    let grown = [&original[..2], &forms[near]].concat();
    assert_eq!(logical(&mut editor), grown);

    // One step takes the change and the added bytes back, and brings them again.
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor), original);
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(&mut editor), grown);
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(logical(&mut editor), original);

    // Only the bytes that exist count as overwritten.
    editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let call = preview(&mut editor, "call 200", 0, AssemblySpan::CurrentInstruction).unwrap();
    assert_eq!((call.replacement().len(), call.following()), (3, 2));
    assert_eq!(call.added(), 0);
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    let call = preview(&mut editor, "call 200", 0, AssemblySpan::CurrentInstruction).unwrap();
    assert_eq!((call.following(), call.added()), (0, 1));

    // A selected span has only bytes of the file.
    let error = preview(&mut editor, "nop", 0, AssemblySpan::Explicit(4)).unwrap_err();
    assert!(
        error.to_string().contains("The file ends after 2."),
        "{error}"
    );
}

/// A device and another source of a fixed length take no more bytes.
#[test]
fn a_source_of_a_fixed_length_refuses_a_longer_last_instruction() {
    struct Fixed(MemorySource);

    impl ByteSource for Fixed {
        fn len(&self) -> u64 {
            self.0.len()
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            self.0.read_at(offset, out)
        }

        fn supports_structural_edits(&self) -> bool {
            false
        }
    }

    let source = Fixed(MemorySource::new(vec![0x90, 0x90]));
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let error = editor
        .preview_assembly_patch(
            "jmp 10",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("The instruction needs 5 bytes. The file ends after 2."),
        "{error}"
    );
    assert!(!editor.document().is_dirty());
}

/// A recording takes the growth too, and only at the end of a file.
#[test]
fn a_recorded_instruction_adds_its_bytes_again() {
    let stored = [0x90, 0x90];
    let encoding = [0xe9, 0x0b, 0, 0, 0];
    let replay = AssemblyReplay::new(
        FileRange {
            offset: FileOffset::new(0),
            len: 2,
        },
        VirtualAddress::new(0x1000),
        DecodeMode::X86_32,
        &encoding,
        AssemblyPadding::Preserve,
        Sha256::digest(stored).into(),
    )
    .unwrap();
    for (bytes, result) in [(&stored[..], Ok(())), (&[0x90; 8], Err(()))] {
        let mut editor = raw(bytes, DecodeMode::X86_32, false);
        editor.dispatch(Command::BeginEdit).unwrap();
        let played = editor.dispatch(Command::ReplayAssembly(replay));
        assert_eq!(played.is_ok(), result.is_ok(), "{played:?}");
        if result.is_ok() {
            assert_eq!(logical(&mut editor), encoding);
        } else {
            let error = played.unwrap_err().to_string();
            assert!(error.contains("requires its end there"), "{error}");
            assert_eq!(logical(&mut editor), bytes);
        }
    }

    // The recorder writes the same step for a change at the end.
    let mut editor = raw(&stored, DecodeMode::X86_32, false);
    editor.begin_recording().unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    let patch = editor
        .preview_assembly_patch(
            "jmp 10",
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Preserve,
        )
        .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
    assert_eq!(logical(&mut editor), encoding);
    editor.finish_recording().unwrap();
}

/// Alt+F2 replaces a longer instruction that also reads as `nop`.
#[test]
fn nops_replace_every_form_of_nop() {
    for (mode, stored, expected) in [
        (DecodeMode::X86_32, &[0x66, 0x90][..], &[0x90, 0x90][..]),
        (DecodeMode::X86_64, &[0x66, 0x90], &[0x90, 0x90]),
        (DecodeMode::X86_32, &[0x90], &[0x90]),
    ] {
        let bytes = [stored, &[0xc3]].concat();
        let mut editor = raw(&bytes, mode, false).with_hiew_x86_decode();
        editor.dispatch(Command::BeginEdit).unwrap();
        assert_eq!(editor.assembly_site().unwrap().1.text, "nop", "{mode:?}");
        editor.dispatch(Command::NopInstruction).unwrap();
        assert_eq!(
            logical(&mut editor),
            [expected, &[0xc3]].concat(),
            "{mode:?}"
        );
    }
}
