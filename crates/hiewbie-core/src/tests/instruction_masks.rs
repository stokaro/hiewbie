use super::*;
use crate::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
use crate::formats::{Endian, FileRange, VirtualAddress};
use crate::instructions::DecodeMode;
use crate::search::{
    InstructionPatternPlan, InstructionSearchContext, InstructionSearchData,
    InstructionSearchMapping, InstructionSearchRevision,
};
use crate::wildcard::CharacterMask;

fn returns() -> Vec<u8> {
    serde_json::from_str(include_str!(
        "../../../../tests/fixtures/h19-instruction-masks.json"
    ))
    .unwrap()
}

fn run(
    source: &[u8],
    mode: DecodeMode,
    query: &str,
    step: InstructionSearchStep,
    direction: SearchDirection,
    scope: std::ops::Range<u64>,
) -> Vec<(u64, u64)> {
    run_with_editor(
        raw_code_editor(source, mode),
        source,
        mode,
        query,
        step,
        direction,
        scope,
    )
}

fn run_with_editor(
    mut editor: Editor<MemorySource>,
    source: &[u8],
    mode: DecodeMode,
    query: &str,
    step: InstructionSearchStep,
    direction: SearchDirection,
    scope: std::ops::Range<u64>,
) -> Vec<(u64, u64)> {
    let mut request = editor
        .instruction_pattern_request(query, mode, step)
        .unwrap();
    request.direction = direction;
    request.scope = Some(offset(scope.start)..offset(scope.end));
    let mut stream = SearchStream::new(
        request,
        editor.document().len(),
        editor.document().generation(),
    );
    assert_eq!(stream.match_len(), 0, "variable width for {query}");
    let mut hits = Vec::new();
    for _ in 0..8192 {
        // Every multi-byte decode and every slash sequence has to resume.
        match stream.step(editor.document_mut(), 1).unwrap() {
            SearchProgress::Pending { .. } => assert_eq!(stream.last_match_range(), None),
            SearchProgress::Found(start) => {
                let found = stream.last_match_range().unwrap();
                assert_eq!(start, found.offset);
                assert!(scope.start <= start.get() && found.end().unwrap().get() <= scope.end);
                hits.push((start.get(), found.len));
            }
            SearchProgress::Counted(_) | SearchProgress::DifferentByteMiss { .. } => {
                panic!("unexpected byte search")
            }
            SearchProgress::NotFound => {
                assert_eq!(stream.last_match_range(), None);
                assert_eq!(editor.cursor(), offset(0));
                assert_eq!(logical(editor.document_mut()), source);
                assert!(!editor.document().is_dirty());
                return hits;
            }
        }
    }
    panic!("search for {query} stalled");
}

#[test]
fn h19_forward_replay_matches_the_observed_windows_offsets() {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Fixture {
        bytes: Vec<u8>,
        searches: Vec<Observation>,
    }

    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Observation {
        mask: String,
        hits: Vec<u64>,
        end: End,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "kebab-case")]
    enum End {
        Sample,
        Miss,
        LastRow,
    }

    let inputs: Vec<Fixture> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/h19-forward-masks.json"
    ))
    .unwrap();
    assert_eq!(inputs.len(), 23);
    let mut cases = std::collections::BTreeSet::new();
    let (mut hits, mut misses, mut quiet) = (0, 0, 0);
    for input in &inputs {
        for observed in &input.searches {
            let mask = &observed.mask;
            assert!(cases.insert((&input.bytes, mask)));
            // Branch operands in the reference include the absolute target.
            let mode = DecodeMode::X86_16;
            let mut editor = raw_code_editor(&input.bytes, mode);
            editor
                .dispatch(Command::SetRawBase(VirtualAddress::new(0)))
                .unwrap();
            let actual = run_with_editor(
                editor,
                &input.bytes,
                mode,
                mask,
                InstructionSearchStep::Command,
                SearchDirection::Forward,
                0..input.bytes.len() as u64,
            );
            let starts: Vec<_> = actual.iter().map(|(start, _)| *start).collect();
            hits += observed.hits.len();
            match observed.end {
                // A finite trace does not imply a miss after its last hit.
                End::Sample => {
                    assert!(!observed.hits.is_empty());
                    assert!(starts.starts_with(&observed.hits), "{mask:?} {actual:?}");
                }
                End::Miss => {
                    misses += 1;
                    assert_eq!(starts, observed.hits, "{mask:?}");
                }
                End::LastRow => {
                    quiet += 1;
                    assert_eq!(starts, observed.hits, "{mask:?}");
                    let &(offset, len) = actual.last().unwrap();
                    assert_eq!(offset + len, input.bytes.len() as u64);
                }
            }
        }
    }
    assert_eq!((cases.len(), hits, misses, quiet), (113, 141, 48, 3));
}

#[test]
fn h19_mask_sequences_obey_inclusive_block_edges_in_both_directions() {
    let source = returns();
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
            for direction in [SearchDirection::Forward, SearchDirection::Backward] {
                for (query, expected) in [
                    (
                        "*RET*",
                        &[(1, 1), (3, 3), (7, 1), (9, 3), (13, 1), (15, 1)][..],
                    ),
                    ("nop/ret*", &[(0, 2), (2, 4), (6, 2), (8, 4), (14, 2)]),
                    ("*retn*/*nop*", &[(1, 2), (3, 4)]),
                    ("ret?*", &[(1, 1), (3, 3), (7, 1), (9, 3), (15, 1)]),
                ] {
                    for range in [0..16, 2..6, 2..5, 3..6, 0..0] {
                        let mut want: Vec<_> = expected
                            .iter()
                            .copied()
                            .filter(|&(off, len)| range.start <= off && off + len <= range.end)
                            .collect();
                        if direction == SearchDirection::Backward {
                            want.reverse();
                        }
                        assert_eq!(
                            run(&source, mode, query, step, direction, range.clone()),
                            want,
                            "{mode:?} {step:?} {direction:?} {query} {range:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn h19_mask_uses_the_whole_hiew_instruction_including_return_separator() {
    let source = returns();
    let hits = |query| {
        run(
            &source,
            DecodeMode::X86_16,
            query,
            InstructionSearchStep::Command,
            SearchDirection::Forward,
            0..16,
        )
    };
    for query in [
        "*ret",
        "*retn",
        "ret?",
        "retn*3",
        "nop//ret*",
        "re{}*",
        "re{z-a}*",
    ] {
        assert!(hits(query).is_empty(), "{query}");
    }
    for query in [
        "retn 3*",
        "retn*3*",
        "re{t-u}n?3*",
        "ret{!f} 3*",
        "**RETN*3**",
    ] {
        assert_eq!(hits(query), [(3, 3)], "{query}");
    }
    assert_eq!(hits("retn*;*"), [(1, 1), (3, 3), (15, 1)]);
    assert_eq!(hits("*ret*/"), hits("*ret*"));

    // An otherwise literal *text* is one substring, even across a slash.
    for literal in ["*/*", "*/ret*", "*op/re*", "*nop/ret*"] {
        assert!(hits(literal).is_empty(), "{literal}");
    }
    for sequence in ["*/ret?*", "*op/re?*", "*{no}op/ret*", "*/ret*/"] {
        assert_eq!(
            hits(sequence),
            [(0, 2), (2, 4), (6, 2), (8, 4), (14, 2)],
            "{sequence}"
        );
    }
    assert_eq!(
        hits("*/*ret*"),
        [(0, 2), (2, 4), (6, 2), (8, 4), (12, 2), (14, 2)]
    );
    assert_eq!(
        hits("!ret*"),
        [(0, 1), (2, 1), (6, 1), (8, 1), (12, 1), (13, 1), (14, 1)]
    );
    assert_eq!(hits("*^*"), hits("*ret*"));
    assert_eq!(hits("{nm}op"), hits("n?p"));
    assert_eq!(
        hits("n?p"),
        [(0, 1), (2, 1), (6, 1), (8, 1), (12, 1), (14, 1)]
    );
    assert!(!InstructionSearchPart::is_mask("!nop", DecodeMode::X86_16));
    assert!(InstructionSearchPart::is_mask("!n?p", DecodeMode::X86_16));
}

#[test]
fn h19_mask_uses_hiew_operand_width_and_both_register_encodings() {
    let source = [
        0x90, 0xb8, 3, 0, 0x90, 0xb8, 0x44, 0x12, 0x90, 0x8b, 0xc3, 0x90, 0x89, 0xd8, 0x90, 0x50,
        0x90, 0x58, 0x90, 0x40, 0x90, 0xc3,
    ];
    let hits = |query| {
        run(
            &source,
            DecodeMode::X86_16,
            query,
            InstructionSearchStep::Command,
            SearchDirection::Forward,
            0..source.len() as u64,
        )
    };
    assert_eq!(hits("mov ax,*"), [(1, 3), (5, 3), (9, 2), (12, 2)]);
    assert_eq!(hits("mov?ax,*"), hits("mov ax,*"));
    assert_eq!(hits("mov ax,01244*"), [(5, 3)]);
    assert_eq!(hits("*ax,bx"), [(9, 2), (12, 2)]);
    assert_eq!(hits("mov*3"), [(1, 3)]);
    assert_eq!(hits("push ?x"), [(15, 1)]);
    for query in [
        "movax,*",
        "mov  ax,*",
        "mov ax,1244*",
        "*1244",
        "*ax, bx",
        "mov*03*",
    ] {
        assert!(hits(query).is_empty(), "{query}");
    }
}

#[test]
fn h19_mask_steps_by_byte_or_command_and_skips_truncated_encodings() {
    let bytes = [0xb8, 0xc3, 0, 0, 0, 0x90, 0xc3, 0xc2, 3];
    for (step, want) in [
        (InstructionSearchStep::Command, &[(6, 1)][..]),
        (InstructionSearchStep::Byte, &[(1, 1), (6, 1)]),
    ] {
        assert_eq!(
            run(
                &bytes,
                DecodeMode::X86_32,
                "*ret*",
                step,
                SearchDirection::Forward,
                0..9
            ),
            want
        );
    }
    let bytes = [0xc0, 3, 0x5f, 0xd6, 0xc0, 3, 0x5f, 0xd6, 0xc0];
    assert_eq!(
        run(
            &bytes,
            DecodeMode::Aarch64,
            "ret*",
            InstructionSearchStep::Command,
            SearchDirection::Backward,
            0..9
        ),
        [(4, 4), (0, 4)]
    );
    assert!(
        run(
            &bytes,
            DecodeMode::Aarch64,
            "ret*/ret*",
            InstructionSearchStep::Command,
            SearchDirection::Forward,
            0..7
        )
        .is_empty()
    );
}

#[test]
fn h19_mask_sequences_can_overlap_at_the_next_decoded_row() {
    let source = [0xc2, 3, 0, 0xc3, 0xcb, 0xcf, 0x90];
    for (direction, expected) in [
        (SearchDirection::Forward, [(0, 4), (3, 2), (4, 2)]),
        (SearchDirection::Backward, [(4, 2), (3, 2), (0, 4)]),
    ] {
        assert_eq!(
            run(
                &source,
                DecodeMode::X86_16,
                "*ret*/*ret*",
                InstructionSearchStep::Command,
                direction,
                0..7
            ),
            expected,
        );
    }
    let source = [0x90, 0x40, 0x90, 0x40, 0x90, 0x40, 0x90, 0xc3];
    assert_eq!(
        run(
            &source,
            DecodeMode::X86_16,
            "nop/inc*/nop",
            InstructionSearchStep::Command,
            SearchDirection::Forward,
            0..8
        ),
        [(0, 3), (2, 3), (4, 3)]
    );
}

#[test]
fn h19_masks_consume_grouped_x86_padding_like_decode() {
    for pad in [0x90, 0xcc] {
        let mut source = [pad; 37];
        source[36] = 0xc3;
        let scan = |query, scope| {
            run(
                &source,
                DecodeMode::X86_16,
                query,
                InstructionSearchStep::Command,
                SearchDirection::Forward,
                scope,
            )
        };
        assert_eq!(scan("*", 0..37), [(0, 15), (15, 15), (30, 6), (36, 1)]);
        assert_eq!(scan("*", 0..17), [(0, 15), (15, 2)]);
        assert_eq!(scan("?*/ret*", 0..37), [(30, 7)]);
        assert_eq!(scan("*", 31..36), [(31, 5)]);
    }
    let source = [0x90, 0x90, 0xc3];
    for (pattern, expected) in [("n?p/n?p", &[][..]), ("nop/ret*", &[(0, 3)][..])] {
        assert_eq!(
            run(
                &source,
                DecodeMode::X86_16,
                pattern,
                InstructionSearchStep::Command,
                SearchDirection::Forward,
                0..3
            ),
            expected
        );
    }
    // A caller asking for the assembler encoding still sees each physical 90.
    let mut editor = raw_code_editor(&source, DecodeMode::X86_16);
    let literal = editor
        .instruction_pattern_request("nop", DecodeMode::X86_16, InstructionSearchStep::Command)
        .unwrap();
    editor.start_search(literal);
    for expected in [0, 1] {
        if expected != 0 {
            assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        }
        assert_eq!(
            finish_instruction_search(&mut editor),
            Some(SearchProgress::Found(offset(expected)))
        );
        assert_eq!(editor.last_search_match().unwrap().len, 1);
    }
}

#[test]
fn h19_mask_preserves_target_numbers_across_scan_steps_and_repeats() {
    // At 01h and 09h HIEW prints jmps 000000007 --↓1 and jz 00000000C --↓2.
    let bytes = [
        0x90, 0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3, 0x90, 0x74, 1, 0x90, 0xc3, 0x90,
    ];
    let matches = |source: &[u8], query| {
        run(
            source,
            DecodeMode::X86_16,
            query,
            InstructionSearchStep::Command,
            SearchDirection::Forward,
            0..source.len() as u64,
        )
    };
    assert_eq!(matches(&bytes, "*--?1"), [(1, 2)]);
    assert_eq!(matches(&bytes, "*--?2"), [(9, 2)]);
    assert_eq!(matches(&bytes, "j*--??"), [(1, 2), (9, 2)]);
    assert!(matches(&bytes, "ret*/ nop").is_empty());
    assert_eq!(matches(&bytes, "ret*/nop"), [(7, 2), (12, 2)]);
    let shared = [0x90, 0xeb, 5, 0x90, 0xeb, 2, 0x90, 0x90, 0xcc];
    assert_eq!(matches(&shared, "*--?1"), [(1, 2), (4, 2)]);
    assert!(matches(&shared, "*--?2").is_empty());
    let outside = [0x90, 0xeb, 0x40, 0x90, 0xeb, 0xfa, 0x90, 0xc3];
    assert_eq!(matches(&outside, "*--X"), [(1, 2)]);
    assert_eq!(matches(&outside, "*--?1"), [(4, 2)]);

    let mode = DecodeMode::X86_16;
    let mut editor = raw_code_editor(&bytes, mode);
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0)))
        .unwrap();
    let rows = editor.code_rows(16).unwrap();
    assert_eq!(
        rows.iter()
            .filter_map(|row| row.branch_label)
            .collect::<String>(),
        "12"
    );
    for (query, expected) in [
        ("jmps 000000007*", Some(1)),
        ("j*000000007", None),
        ("*--?2", Some(9)),
    ] {
        let request = editor
            .instruction_mask_request(query, mode, InstructionSearchStep::Command)
            .unwrap();
        editor.start_search_at(request, offset(if query == "*--?2" { 9 } else { 0 }));
        assert_eq!(
            finish_instruction_search(&mut editor),
            Some(
                expected.map_or(SearchProgress::NotFound, |position| SearchProgress::Found(
                    offset(position)
                ))
            )
        );
    }
    assert_eq!(logical(editor.document_mut()), bytes);
}

#[test]
fn h19_mask_sequences_require_unique_address_and_file_backing_without_data() {
    let mapping = |start, len, address| InstructionSearchMapping {
        file: FileRange {
            offset: offset(start),
            len,
        },
        address: VirtualAddress::new(address),
        executable: true,
        origin: 0,
    };
    let scan = |mappings, data| {
        let mut document = memory(&[0x90, 0xc2, 3, 0]);
        let request = SearchRequest::instruction_masks(
            InstructionPatternPlan {
                parts: vec![CharacterMask::new("n?p"), CharacterMask::new("*ret*")],
                revision: InstructionSearchRevision {
                    document: document.revision().unwrap(),
                    context: InstructionSearchContext {
                        interpretation_revision: 0,
                        hiew_x86: false,
                    },
                },
                mode: DecodeMode::X86_32,
                endian: Endian::Little,
                cpu: None,
                arm_revision: None,
                mappings,
                data: InstructionSearchData::checked(data, false),
                raw_base: None,
                object: None,
                step: InstructionSearchStep::Command,
            },
            Default::default(),
        )
        .unwrap();
        let mut search = Search::from_request(&request, offset(0), document.generation());
        for _ in 0..32 {
            if !matches!(
                search.step(&mut document, 1).unwrap(),
                SearchProgress::Pending { .. }
            ) {
                return search.match_range();
            }
        }
        panic!("no mapping progress")
    };
    let mapped = vec![mapping(0, 1, 0x1000), mapping(1, 3, 0x1001)];
    assert_eq!(
        scan(mapped.clone(), vec![]),
        Some(FileRange {
            offset: offset(0),
            len: 4
        })
    );
    for gap in [1, 2, 3] {
        assert_eq!(
            scan(
                mapped.clone(),
                vec![FileRange {
                    offset: offset(gap),
                    len: 1
                }]
            ),
            None
        );
    }
    for mappings in [
        vec![mapping(0, 1, 0x1000), mapping(1, 3, 0x2000)],
        vec![mapping(0, 2, 0x1000), mapping(3, 1, 0x1003)],
        vec![mapping(0, 4, 0x1000), mapping(2, 1, 0x2000)],
        vec![mapping(0, 4, 0x1000), mapping(5, 1, 0x1002)],
    ] {
        assert_eq!(scan(mappings, vec![]), None);
    }
}

#[test]
fn h19_mask_rejects_stale_profiles_and_preserves_a_completed_query_on_cancel() {
    let mut editor = raw_code_editor(&returns(), DecodeMode::X86_32);
    let request = |editor: &mut Editor<MemorySource>, s: &str| {
        editor.instruction_mask_request(s, DecodeMode::X86_32, InstructionSearchStep::Command)
    };
    assert!(matches!(
        request(&mut editor, &"*".repeat(MAX_SEARCH_PATTERN_BYTES + 1)),
        Err(Error::InvalidPattern(_))
    ));
    assert!(matches!(
        request(&mut editor, ""),
        Err(Error::InvalidPattern(_))
    ));
    let first = request(&mut editor, "*ret*").unwrap();
    editor.start_search(first);
    assert_eq!(
        finish_instruction_search(&mut editor),
        Some(SearchProgress::Found(offset(1)))
    );
    let previous = editor.last_search_match();
    let interrupted = request(&mut editor, "*nop*/ret*").unwrap();
    editor.start_search(interrupted);
    assert!(matches!(
        editor.step_search(1).unwrap(),
        Some(SearchProgress::Pending { .. })
    ));
    editor.interrupt_search();
    assert_eq!(editor.last_search_match(), previous);
    assert_eq!(editor.repeat_search(), SearchRepeat::Started);
    assert_eq!(
        finish_instruction_search(&mut editor),
        Some(SearchProgress::Found(offset(3)))
    );
    assert_eq!(editor.last_search_match().unwrap().len, 3);
    let stale = request(&mut editor, "*ret*").unwrap();
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x2000)))
        .unwrap();
    editor.start_search(stale);
    assert!(editor.step_search(64).is_err());
    assert_eq!(editor.cursor(), offset(3));
    assert_eq!(logical(editor.document_mut()), returns());
    assert!(!editor.document().is_dirty());
}

/// The rows of Decode are the reference: a mask with the whole text of a row
/// finds the rows with this text and no others.
#[test]
fn arm_and_thumb_masks_match_the_text_of_decode() {
    let arm = [
        0xe1a0_0000_u32, // mov r0, r0
        0xe92d_0003,     // push {r0, r1}
        0x03a0_1001,     // moveq r1, 0x1
        0xeaff_fffb,     // b to the start
        0xe92d_0003,
        0xe12f_ff1e, // bx lr
    ];
    let thumb = [
        0xbf18_u16, // it ne
        0x2001,     // movne r0, 0x1
        0x2001,     // movs r0, 0x1
        0xf000, 0xf806, // bl, whose second half looks like a first one
        0xbf06, // itte eq
        0x2002, // moveq r0, 0x2
        0xf8d0, 0x1004, // ldr.w r1, [r0, 4] with eq
        0x2002, // movne r0, 0x2
        0x2002, // movs r0, 0x2
        0xf7ff, 0xbf08, // b.w, whose second half looks like it eq
        0x2002, // movs r0, 0x2
        0xf000, 0xf800, 0xf000, 0xf800, // two calls before a block
        0xbf08, // it eq
        0x2002, // moveq r0, 0x2
        0x4770, // bx lr
    ];
    for order in [Endian::Little, Endian::Big] {
        let bytes = |little: Vec<u8>, width: usize| match order {
            Endian::Little => little,
            Endian::Big => little
                .chunks(width)
                .flat_map(|unit| unit.iter().rev().copied())
                .collect(),
        };
        for (mode, source) in [
            (
                DecodeMode::Arm,
                bytes(arm.iter().flat_map(|word| word.to_le_bytes()).collect(), 4),
            ),
            (
                DecodeMode::Thumb,
                bytes(
                    thumb.iter().flat_map(|word| word.to_le_bytes()).collect(),
                    2,
                ),
            ),
        ] {
            let editor = || {
                let mut editor = raw_code_editor(&source, mode);
                editor.dispatch(Command::SetEndian(Some(order))).unwrap();
                editor
            };
            let rows: Vec<_> = editor()
                .code_rows(32)
                .unwrap()
                .into_iter()
                .map(|row| {
                    let length = row.instruction.length as u64;
                    (row.offset.get(), length, row.instruction.text)
                })
                .collect();
            assert_eq!(
                rows.last().map(|row| row.0 + row.1),
                Some(source.len() as u64)
            );
            for (_, _, text) in &rows {
                let expected: Vec<_> = rows
                    .iter()
                    .filter(|row| row.2 == *text)
                    .map(|row| (row.0, row.1))
                    .collect();
                // A brace starts a set in a mask, also for a register list.
                let mask = format!("*{}", text.replace(['{', '}'], "?"));
                for direction in [SearchDirection::Forward, SearchDirection::Backward] {
                    let mut hits = run_with_editor(
                        editor(),
                        &source,
                        mode,
                        &mask,
                        InstructionSearchStep::Command,
                        direction,
                        0..source.len() as u64,
                    );
                    hits.sort_unstable();
                    assert_eq!(hits, expected, "{mode:?} {order:?} {direction:?} {text}");
                }
            }
        }
    }
}

fn thumb_hits(
    source: &[u8],
    query: &str,
    step: InstructionSearchStep,
    direction: SearchDirection,
) -> Vec<(u64, u64)> {
    let mut editor = raw_code_editor(source, DecodeMode::Thumb);
    let mut request = editor
        .instruction_pattern_request(query, DecodeMode::Thumb, step)
        .unwrap();
    request.direction = direction;
    let len = editor.document().len();
    request.scope = Some(offset(0)..offset(len));
    let mut stream = SearchStream::new(request, len, editor.document().generation());
    let mut hits = Vec::new();
    loop {
        match stream.step(editor.document_mut(), 1).unwrap() {
            SearchProgress::Pending { .. } => {}
            SearchProgress::Found(_) => {
                let found = stream.last_match_range().unwrap();
                hits.push((found.offset.get(), found.len));
            }
            _ => return hits,
        }
    }
}

/// The second half of `ldr.w r1, [r0, 4]` is `asrs r4, r0, 0x20`.
#[test]
fn a_backward_thumb_search_by_command_skips_the_end_of_a_long_instruction() {
    let code =
        |words: &[u16]| -> Vec<u8> { words.iter().flat_map(|word| word.to_le_bytes()).collect() };
    let source = code(&[0x1004, 0xf8d0, 0x1004, 0x4770]);
    for query in ["asrs r4, r0, 0x20", "asrs*"] {
        for (step, direction, expected) in [
            (
                InstructionSearchStep::Command,
                SearchDirection::Backward,
                &[(0, 2)][..],
            ),
            (
                InstructionSearchStep::Command,
                SearchDirection::Forward,
                &[(0, 2)],
            ),
            (
                InstructionSearchStep::Byte,
                SearchDirection::Backward,
                &[(4, 2), (0, 2)],
            ),
        ] {
            let hits = thumb_hits(&source, query, step, direction);
            assert_eq!(hits, expected, "{query} {step:?} {direction:?}");
        }
    }
    // The end of the data in front of the code only looks like a first half.
    let source = code(&[0x8000, 0xec00, 0xb510, 0x4770]);
    let hits = thumb_hits(
        &source,
        "push*",
        InstructionSearchStep::Command,
        SearchDirection::Backward,
    );
    assert_eq!(hits, [(4, 2)]);
}

#[test]
fn thumb_mask_sequences_follow_an_it_block() {
    let source: Vec<u8> = [0xbf18_u16, 0x2001, 0x4770, 0xbf08, 0x2001, 0x4770]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    let hits = |query: &str, direction, scope| {
        run(
            &source,
            DecodeMode::Thumb,
            query,
            InstructionSearchStep::Command,
            direction,
            scope,
        )
    };
    use SearchDirection::{Backward, Forward};
    assert_eq!(hits("it*/mov?? *", Forward, 0..12), [(0, 4), (6, 4)]);
    assert_eq!(hits("moveq*/bx*", Forward, 0..12), [(8, 4)]);
    assert_eq!(hits("moveq*/bx*", Backward, 0..12), [(8, 4)]);
    assert_eq!(hits("movs*", Forward, 0..12), []);
    // The block starts after the IT instruction, whose condition stays.
    assert_eq!(hits("movne*", Forward, 2..12), [(2, 2)]);
}

/// The search fixes that HIEW 8.81 and 8.82 announce (#195): a mask with
/// only a leading star, and rows that have a comment.
#[test]
fn a_leading_star_and_commented_rows_do_not_hide_an_instruction() {
    let bytes = [
        0x90, 0x8b, 0xc1, 0x03, 0xc1, 0x90, 0x8b, 0xd8, 0x03, 0xc1, 0xc3,
    ];
    let mode = DecodeMode::X86_32;
    for commented in [false, true] {
        for (query, expected) in [
            ("*eax,ecx", &[(1, 2), (3, 2), (8, 2)][..]),
            ("*,eax", &[(6, 2)]),
            ("mov*/add*", &[(1, 4), (6, 4)]),
            ("*ebx,eax/add*/ret*", &[(6, 5)]),
        ] {
            for direction in [SearchDirection::Forward, SearchDirection::Backward] {
                let mut editor = raw_code_editor(&bytes, mode);
                if commented {
                    for at in [1, 3, 6, 8] {
                        editor.dispatch(Command::Goto(offset(at))).unwrap();
                        editor
                            .dispatch(Command::SetAnnotationText {
                                kind: TextAnnotation::Comment,
                                domain: AnnotationDomain::File,
                                text: AnnotationText::new("a comment").unwrap(),
                                id: None,
                            })
                            .unwrap();
                    }
                    editor.dispatch(Command::Goto(offset(0))).unwrap();
                    assert_eq!(editor.annotations().entries().len(), 4);
                }
                let mut hits = run_with_editor(
                    editor,
                    &bytes,
                    mode,
                    query,
                    InstructionSearchStep::Command,
                    direction,
                    0..bytes.len() as u64,
                );
                hits.sort_unstable();
                assert_eq!(hits, expected, "{query} {direction:?} {commented}");
            }
        }
    }
}
