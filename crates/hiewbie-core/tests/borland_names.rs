use hiewbie_core::{
    Document, Editor, MemorySource,
    annotations::{
        AnnotationDomain,
        name_transfer::{ImportChoice, NameFormat, parse, parse_linker_map},
    },
};

#[path = "../../../tests/fixtures/pe_navigation.rs"]
mod image;

// Original symbols and segment layout, following the independently observed
// ILINK32 5.00 detailed report. The BSS group lives inside PE .data.
const MAP: &str = concat!(
    "\r\n Start         Length     Name                   Class\r\n",
    " 0001:00401000 000000180H _TEXT                  CODE\r\n",
    " 0002:00402000 000000100H _DATA                  DATA\r\n",
    " 0003:00402200 000000030H _BSS                   BSS\r\n",
    " 0004:00000000 000000010H _TLS                   TLS\r\n",
    "\r\nDetailed map of segments\r\n",
    " 0001:00000000 00000180 C=CODE S=_TEXT G=(none) M=fixture.obj ACBP=A9\r\n",
    "\r\n  Address         Publics by Name\r\n\r\n",
    " 0001:00000004      AliasA\r\n",
    " 0001:00000004      AliasZ\r\n",
    " 0002:00000020      DataValue\r\n",
    " 0001:00000020      Entry probe(int)\r\n",
    " 0004:00000000      ThreadValue\r\n",
    " 0003:00000004      ZeroFill\r\n",
    "\r\n  Address         Publics by Value\r\n\r\n",
    " 0001:00000004      AliasZ\r\n",
    " 0001:00000004      AliasA\r\n",
    " 0001:00000020      Entry probe(int)\r\n",
    " 0002:00000020      DataValue\r\n",
    " 0003:00000004      ZeroFill\r\n",
    " 0004:00000000      ThreadValue\r\n",
);

fn pe() -> Vec<u8> {
    let mut bytes = image::pe32();
    image::put32(&mut bytes, image::DATA_HEADER + 8, 0x280);
    bytes
}

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

#[test]
fn resolves_borland_addresses_and_exposes_aliases_and_unbacked_names() {
    let initial = pe();
    let mut editor = editor(initial.clone());
    let preview = editor
        .preview_name_transfer(parse_linker_map(MAP.as_bytes()).unwrap())
        .unwrap();
    assert_eq!(
        preview
            .rows()
            .map(|(anchor, value)| {
                (
                    anchor.domain,
                    anchor.address,
                    anchor.offset.expect("file-backed fixture"),
                    value.text().unwrap(),
                )
            })
            .collect::<Vec<_>>(),
        [
            (
                AnnotationDomain::Virtual,
                0x401020,
                0x220,
                "Entry probe(int)"
            ),
            (AnnotationDomain::Virtual, 0x402020, 0x420, "DataValue"),
        ],
    );
    assert_eq!(
        preview
            .skipped_map_names()
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["AliasA", "AliasZ", "ZeroFill", "ThreadValue"],
    );
    assert!(editor.annotations().entries().is_empty());
    editor
        .apply_name_transfer(&preview, ImportChoice::Merge)
        .unwrap();
    assert_eq!(
        editor.export_names(NameFormat::Namet).unwrap(),
        b".00401020  Entry probe(int)\r\n.00402020  DataValue\r\n"
    );
    assert_eq!(editor.document().source().as_slice(), initial);
    assert!(
        editor
            .apply_name_transfer(&preview, ImportChoice::Replace)
            .is_err()
    );
}

#[test]
fn applies_only_the_chosen_alias_and_refuses_an_empty_replace() {
    let alias_map = MAP
        .lines()
        .filter(|line| !line.contains("Entry probe(int)") && !line.contains("DataValue"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut editor = editor(pe());
    let kept = parse(b"00000220 Existing\n", NameFormat::Namet).unwrap();
    let existing = editor.preview_name_transfer(kept).unwrap();
    editor
        .apply_name_transfer(&existing, ImportChoice::Merge)
        .unwrap();
    let mut preview = editor
        .preview_name_transfer(parse_linker_map(alias_map.as_bytes()).unwrap())
        .unwrap();
    assert!(
        editor
            .apply_name_transfer(&preview, ImportChoice::Replace)
            .is_err()
    );
    assert_eq!(
        editor.export_names(NameFormat::Namet).unwrap(),
        b" 00000220  Existing\r\n"
    );

    preview.toggle_map_alias(3);
    assert_eq!(preview.selected_alias_count(), 0);
    preview.toggle_map_alias(0);
    assert!(preview.alias_is_selected(0));
    preview.toggle_map_alias(1);
    assert!(!preview.alias_is_selected(0));
    assert!(preview.alias_is_selected(1));
    preview.toggle_map_alias(1);
    assert_eq!(preview.selected_alias_count(), 0);
    preview.toggle_map_alias(1);
    editor
        .apply_name_transfer(&preview, ImportChoice::Replace)
        .unwrap();
    assert_eq!(
        editor.export_names(NameFormat::Namet).unwrap(),
        b".00401004  AliasZ\r\n"
    );
}

#[test]
fn grouped_detailed_rows_use_logical_public_addresses() {
    // ILINK32 5.00 reported these DGROUP coordinates for an OMF object.
    let report = concat!(
        " Start Length Name Class\r\n",
        " 0001:00501000 000000009H _TEXT CODE\r\n",
        " 0002:00502000 000000008H _DATA DATA\r\n",
        " 0003:00502008 000000000H _BSS BSS\r\n",
        "\r\nDetailed map of segments\r\n",
        " 0001:00000000 00000009 C=CODE S=_TEXT G=(none) M=fixture.obj ACBP=A9\r\n",
        " 0002:00000008 00000008 C=DATA S=_DATA G=DGROUP M=fixture.obj ACBP=A9\r\n",
        " 0003:00000000 00000008 C=BSS S=_BSS G=DGROUP M=fixture.obj ACBP=A9\r\n",
        "\r\n Address Publics by Name\r\n",
        " 0001:00000006 AliasA\r\n 0001:00000006 AliasZ\r\n 0001:00000000 Entry\r\n",
        "\r\n Address Publics by Value\r\n",
        " 0001:00000000 Entry\r\n 0001:00000006 AliasZ\r\n 0001:00000006 AliasA\r\n",
    );
    let mut image = pe();
    image::put32(&mut image, image::OPTIONAL + 28, 0x500000);
    let mut editor = editor(image.clone());
    let mut preview = editor
        .preview_name_transfer(parse_linker_map(report.as_bytes()).unwrap())
        .unwrap();
    assert_eq!(
        preview
            .rows()
            .map(|(anchor, _)| (anchor.address, anchor.offset.expect("file-backed fixture")))
            .collect::<Vec<_>>(),
        [(0x501000, 0x200)]
    );
    preview.toggle_map_alias(1);
    editor
        .apply_name_transfer(&preview, ImportChoice::Merge)
        .unwrap();
    assert_eq!(
        editor.export_names(NameFormat::Namet).unwrap(),
        b".00501000  Entry\r\n.00501006  AliasZ\r\n"
    );
    assert_eq!(editor.document().source().as_slice(), image);
}

#[test]
fn exports_checked_segment_starts_and_two_public_sort_orders() {
    let mut source = editor(pe());
    let import = parse(
        b"00000220 Entry probe(int)\n.00402020 DataValue\n",
        NameFormat::Namet,
    )
    .unwrap();
    let preview = source.preview_name_transfer(import).unwrap();
    source
        .apply_name_transfer(&preview, ImportChoice::Merge)
        .unwrap();
    let bytes = source.export_names(NameFormat::BorlandMap).unwrap();
    let report = std::str::from_utf8(&bytes).unwrap();
    assert!(report.contains(" 0001:00401000 000000200H .text                  CODE\r\n"));
    assert!(report.contains(" 0002:00402000 000000200H .data                  DATA\r\n"));
    assert!(report.contains("Publics by Name\r\n\r\n 0002:00000020      DataValue\r\n 0001:00000020      Entry probe(int)"));
    assert!(report.contains("Publics by Value\r\n\r\n 0001:00000020      Entry probe(int)\r\n 0002:00000020      DataValue"));
    let mut target = editor(pe());
    let review = target
        .preview_name_transfer(parse_linker_map(&bytes).unwrap())
        .unwrap();
    assert_eq!(
        review
            .rows()
            .map(|(anchor, _)| (anchor.address, anchor.offset.expect("file-backed fixture")))
            .collect::<Vec<_>>(),
        [(0x401020, 0x220), (0x402020, 0x420)]
    );
    target
        .apply_name_transfer(&review, ImportChoice::Merge)
        .unwrap();
    assert_eq!(target.export_names(NameFormat::BorlandMap).unwrap(), bytes);
}

#[test]
fn rejects_conflicting_borland_tables_and_incompatible_images_before_apply() {
    for (from, to, reason) in [
        ("DataValue", "ContradictoryValue", "public tables"),
        (
            "0002:00000020",
            "0002:00000100",
            "outside its logical segment",
        ),
        (
            "0001:00000000 00000180 C=",
            "0005:00000000 00000180 C=",
            "detailed row disagrees",
        ),
        (
            "0001:00000000 00000180 C=",
            "0001:FFFFFFFF 00000180 C=",
            "detailed row disagrees",
        ),
        ("00402200", "00402020", "segments overlap"),
    ] {
        let changed = MAP.replacen(from, to, 1);
        let error = parse_linker_map(changed.as_bytes()).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    let oversized_name = MAP.replace("DataValue", &"x".repeat(1024));
    let error = parse_linker_map(oversized_name.as_bytes()).unwrap_err();
    assert!(error.to_string().contains("1024 bytes"));
    let mut shifted = pe();
    image::put32(&mut shifted, image::OPTIONAL + 28, 0x500000);
    let mut target = editor(shifted);
    let error = target
        .preview_name_transfer(parse_linker_map(MAP.as_bytes()).unwrap())
        .unwrap_err();
    assert!(error.contains("disagrees with the selected PE image"));
    assert!(target.annotations().entries().is_empty());
}
