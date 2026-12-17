use super::*;

fn field(kind: FieldKind, len: u8) -> FormatField {
    FormatField {
        id: 3,
        offset: FileOffset::new(4),
        len,
        kind,
        name: "Value".into(),
        options: Vec::new(),
    }
}

#[test]
fn numbers_show_and_encode_in_their_byte_order() {
    let le = field(FieldKind::UintLe, 2);
    assert_eq!(le.shown(&[0x34, 0x12]), "1234");
    assert_eq!(le.encode("BEEF").unwrap(), [0xef, 0xbe]);
    assert_eq!(le.encode(" 258t ").unwrap(), [0x02, 0x01]);
    assert_eq!(le.encode("0").unwrap(), [0, 0]);
    assert!(
        le.encode("10000")
            .unwrap_err()
            .contains("at most FFFF in 2 bytes")
    );
    assert!(le.encode("65536t").is_err());
    assert!(le.encode("").is_err());
    assert!(le.encode("12G").is_err());
    assert!(le.encode("t").is_err());
    assert!(le.encode("-1t").is_err());

    let be = field(FieldKind::UintBe, 2);
    assert_eq!(be.shown(&[0x12, 0x34]), "1234");
    assert_eq!(be.encode("BEEF").unwrap(), [0xbe, 0xef]);

    let wide = field(FieldKind::UintLe, 8);
    assert_eq!(wide.max_value(), u64::MAX);
    assert_eq!(wide.encode("FFFFFFFFFFFFFFFF").unwrap(), [0xff; 8]);
    assert!(wide.encode("10000000000000000").is_err());
}

#[test]
fn bits_text_and_choices_convert_both_ways() {
    let bits = field(FieldKind::Bits, 1);
    assert_eq!(bits.shown(&[0b1010_0001]), "10100001");
    assert_eq!(bits.encode("101").unwrap(), [0b101]);
    assert!(bits.encode("102").is_err());
    assert!(bits.encode("111111111").is_err());
    assert_eq!(bits.max_chars(), 8);

    let text = field(FieldKind::Text, 6);
    assert_eq!(text.shown(b"AB\x01C\0Z"), "AB.C");
    assert_eq!(text.encode("Hi").unwrap(), b"Hi\0\0\0\0");
    assert_eq!(text.encode("").unwrap(), [0; 6]);
    assert!(text.encode("toolong").is_err());
    assert!(text.encode("caf\u{e9}").is_err());

    let mut choice = field(FieldKind::Choice, 1);
    choice
        .add_option(FieldOption {
            value: 0,
            label: "Any".into(),
        })
        .unwrap();
    choice
        .add_option(FieldOption {
            value: 2,
            label: "Europe".into(),
        })
        .unwrap();
    assert_eq!(choice.shown(&[2]), "Europe");
    assert_eq!(choice.shown(&[7]), "");
    assert_eq!(choice.encode("Europe").unwrap(), [2]);
    assert!(choice.encode("Mars").is_err());
}

#[test]
fn fields_and_options_are_checked() {
    let mut choice = field(FieldKind::Choice, 1);
    assert_eq!(
        choice.check(16),
        Err("a choice field needs at least one O record after it")
    );
    let option = |value, label: &str| FieldOption {
        value,
        label: label.into(),
    };
    assert_eq!(
        choice.add_option(option(256, "Big")),
        Err("an option value does not fit the bytes of its field")
    );
    assert_eq!(
        choice.add_option(option(1, " padded")),
        Err("an option label has 1 to 40 printable characters")
    );
    choice.add_option(option(1, "One")).unwrap();
    assert_eq!(
        choice.add_option(option(1, "Uno")),
        Err("two options of a field have the same value or label")
    );
    for value in 2..=16 {
        choice
            .add_option(option(value, &format!("V{value}")))
            .unwrap();
    }
    assert_eq!(
        choice.add_option(option(17, "V17")),
        Err("a choice field has at most 16 options")
    );
    assert_eq!(choice.check(16), Ok(()));
    assert_eq!(choice.check(4), Err("a field lies outside the document"));

    let mut number = field(FieldKind::UintLe, 9);
    assert!(number.check(64).is_err());
    number.len = 2;
    assert_eq!(
        number.add_option(option(1, "One")),
        Err("only a choice field has O records")
    );
    number.name = String::new();
    assert_eq!(
        number.check(64),
        Err("a field name has 1 to 40 printable characters")
    );
    let mut text = field(FieldKind::Text, 64);
    assert_eq!(text.check(68), Ok(()));
    text.len = 65;
    assert!(text.check(200).is_err());
}

#[test]
fn a_view_choice_reads_auto_none_or_a_plugin_id() {
    assert_eq!("auto".parse(), Ok(ViewChoice::Auto));
    assert_eq!("none".parse(), Ok(ViewChoice::Off));
    let chosen: ViewChoice = "header-fields".parse().unwrap();
    assert_eq!(chosen.to_string(), "header-fields");
    assert!("Header".parse::<ViewChoice>().is_err());
    assert!("a.b".parse::<ViewChoice>().is_err());
    assert!("".parse::<ViewChoice>().is_err());
}

#[test]
fn a_page_finds_the_link_and_the_field_of_a_row() {
    let page = FormatPage {
        links: vec![PageLink { row: 2, page: 7 }],
        fields: vec![FieldRow {
            row: 0,
            field: field(FieldKind::UintLe, 1),
        }],
    };
    assert_eq!(page.link(2), Some(7));
    assert_eq!(page.link(0), None);
    assert_eq!(page.field(0).map(|field| field.id), Some(3));
    assert!(page.field(2).is_none());
}
