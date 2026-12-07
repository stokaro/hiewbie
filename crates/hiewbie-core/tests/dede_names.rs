use hiewbie_core::{
    Document, Editor, MemorySource,
    annotations::{
        AnnotationDomain,
        name_transfer::{ImportChoice, NameFormat, parse, parse_linker_map},
    },
};

#[path = "../../../tests/fixtures/pe_navigation.rs"]
mod image;

// Original labels and addresses arranged according to the public DeDe 3.11
// export grammar. The image is the independently generated PE32 test image.
const MAP: &str = concat!(
    "\r\n Start         Length     Name                   Class\r\n",
    " 0001:00401000 00000280H  CODE                   CODE\r\n",
    "\r\n\r\n  Address         Publics by Value\r\n\r\n",
    " 0001:00000020       <-Form@Open\r\n",
    " 0001:00000020       ->Notify<+>\r\n",
    " 0001:00000026       *Control\r\n",
    "\r\nProgram entry point at 0001:00401000\r\n",
);

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

#[test]
fn keeps_dede_names_and_references_at_their_backed_virtual_addresses() {
    let input = image::pe32();
    let mut editor = editor(input.clone());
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
                    anchor.offset,
                    value.text().unwrap(),
                )
            })
            .collect::<Vec<_>>(),
        [
            (AnnotationDomain::Virtual, 0x401020, 0x220, "Form@Open"),
            (AnnotationDomain::Virtual, 0x401020, 0x220, "->Notify<+>"),
            (AnnotationDomain::Virtual, 0x401026, 0x226, "*Control"),
        ],
    );
    assert!(editor.annotations().entries().is_empty());
    editor
        .apply_name_transfer(&preview, ImportChoice::Merge)
        .unwrap();
    assert_eq!(
        editor.export_names(NameFormat::Namet).unwrap(),
        b".00401020  Form@Open\r\n.00401020 *->Notify<+>\r\n.00401026 **Control\r\n"
    );
    assert_eq!(
        editor.export_names(NameFormat::DeDeMap).unwrap(),
        MAP.as_bytes()
    );
    assert_eq!(editor.document().source().as_slice(), input);
}

#[test]
fn selects_a_name_and_a_reference_independently_at_the_same_dede_address() {
    let text = MAP.replace(
        " 0001:00000020       ->Notify<+>\r\n",
        " 0001:00000020       <-Form@Alternate\r\n\
          0001:00000020       ->Notify<+>\r\n\
          0001:00000020       *Button\r\n\
          0001:00000020       *Button\r\n",
    );
    let mut editor = editor(image::pe32());
    let mut preview = editor
        .preview_name_transfer(parse_linker_map(text.as_bytes()).unwrap())
        .unwrap();
    assert_eq!(preview.omitted_map_rows, 5);
    assert_eq!(preview.skipped_map_names().len(), 4);
    for (name, comment) in [("Form@Open", false), ("*Button", true)] {
        let index = preview
            .skipped_map_names()
            .iter()
            .position(|row| row.name == name && row.is_comment() == comment)
            .unwrap();
        preview.toggle_map_alias(index);
        assert!(preview.alias_is_selected(index));
    }
    assert_eq!(preview.selected_alias_count(), 2);
    editor
        .apply_name_transfer(&preview, ImportChoice::Merge)
        .unwrap();
    assert_eq!(
        editor.export_names(NameFormat::Namet).unwrap(),
        b".00401020  Form@Open\r\n.00401020 **Button\r\n.00401026 **Control\r\n"
    );
}

#[test]
fn rejects_malformed_dede_records_and_mismatched_images_before_apply() {
    for (from, to, reason) in [
        ("0001:00000020", "0001:00401020", "outside the CODE segment"),
        ("0001:00000020", "0002:00000020", "outside the CODE segment"),
        ("<-Form@Open", "Form@Open", "Unknown DeDe symbol marker"),
        ("<-Form@Open", "<-Two words", "ASCII text without spaces"),
        (
            "Program entry point at 0001:00401000",
            "",
            "Missing DeDe entry point",
        ),
    ] {
        let changed = MAP.replacen(from, to, 1);
        let error = parse_linker_map(changed.as_bytes()).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    let mut editor = editor(image::pe32());
    for (from, to, reason) in [
        (
            "00000280H",
            "00000200H",
            "disagrees with the selected PE image",
        ),
        (
            "point at 0001:00401000",
            "point at 0001:00001000",
            "disagrees with the selected PE image",
        ),
        ("0001:00000026", "0001:00000210", "no unique backed byte"),
    ] {
        let input = MAP.replacen(from, to, 1);
        let imported = parse_linker_map(input.as_bytes()).unwrap();
        let error = editor.preview_name_transfer(imported).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(editor.annotations().entries().is_empty());
    }
}

#[test]
fn rejects_export_of_plain_comments_and_symbols_in_other_sections() {
    for (namet, reason) in [
        (
            &b".00401020 *plain comment\r\n"[..],
            "without a DeDe reference marker",
        ),
        (&b".00402020  data\r\n"[..], "first PE code section"),
    ] {
        let mut editor = editor(image::pe32());
        let preview = editor
            .preview_name_transfer(parse(namet, NameFormat::Namet).unwrap())
            .unwrap();
        editor
            .apply_name_transfer(&preview, ImportChoice::Merge)
            .unwrap();
        assert!(
            editor
                .export_names(NameFormat::DeDeMap)
                .unwrap_err()
                .contains(reason)
        );
        assert_eq!(editor.export_names(NameFormat::Namet).unwrap(), namet);
    }
}
