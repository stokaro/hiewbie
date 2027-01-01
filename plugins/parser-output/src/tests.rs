use crate::fields;
use hiewbie_field_view::{Outcome, View};

const HEAD: &str = "hiewbie-fields\t1\twav\t2.0\n";

#[test]
fn the_lines_of_a_parser_become_fields() {
    let text = format!(
        "{HEAD}0\t4\triff\tstr\t\"RIFF\"\n0x24\t8\tchunks[0]\tchunk\t\n\
         36\t4\tchunks[0].id\tstr\ta\tb\n0\t0\tchunks[0].end\tvalue\t44\nend\n"
    );
    let tree = fields(&text, 44).unwrap();
    assert_eq!(tree.outcome, Outcome::Complete);
    assert_eq!(
        View::new(tree, 0).report(),
        "M 5 fields\nV wav 2.0\nD _root wav_2.0 \n\
         G 0 4   riff = \"RIFF\"\nD riff str \"RIFF\"\n\
         G 36 8     chunks[0]: chunk\nD chunks[0] chunk \n\
         G 36 4       id = a?b\nD chunks[0].id str a?b\n\
         V       end = 44\nD chunks[0].end value 44\n"
    );
}

#[test]
fn a_parser_that_stops_is_never_complete() {
    for (rest, reason) in [
        ("", "the parser did not print its end"),
        ("0\t1\ta\tu1\t0\n", "the parser did not print its end"),
        ("stopped\tno magic\n", "no magic"),
    ] {
        let tree = fields(&format!("{HEAD}{rest}"), 4).unwrap();
        assert_eq!(tree.outcome, Outcome::Incomplete(reason.into()));
    }
    let many: String = (0..20_000)
        .map(|index| format!("0\t1\ta[{index}]\tu1\t0\n"))
        .collect();
    let tree = fields(&format!("{HEAD}{many}end\n"), 4).unwrap();
    assert!(matches!(tree.outcome, Outcome::Incomplete(_)));
    assert_eq!(tree.fields.len(), crate::MAX_FIELDS);
}

#[test]
fn a_wrong_line_refuses_all_of_them() {
    let field = "0\t1\ta\tu1\t0\n";
    for (text, reason) in [
        (String::new(), "printed nothing"),
        ("RIFF\n".into(), "line 1: expected hiewbie-fields"),
        ("hiewbie-fields\t2\ta\t1\n".into(), "line 1: version 2"),
        (format!("{HEAD}0\t1\ta\tu1\n"), "line 2: expected an offset"),
        (format!("{HEAD}-1\t1\ta\tu1\t0\n"), "line 2: an offset and"),
        (
            format!("{HEAD}0\t5\ta\tu1\t0\n"),
            "line 2: the field is outside",
        ),
        (
            format!("{HEAD}18446744073709551615\t2\ta\tu1\t0\n"),
            "line 2: the field is outside",
        ),
        (
            format!("{HEAD}0\t1\ta b\tu1\t0\n"),
            "line 2: a path and a type",
        ),
        (
            format!("{HEAD}0\t1\t\tu1\t0\n"),
            "line 2: a path and a type",
        ),
        (
            format!("{HEAD}{field}{field}"),
            "line 3: another field has the same path",
        ),
        (format!("{HEAD}end\n{field}"), "line 3: text behind the end"),
    ] {
        let error = fields(&text, 4).unwrap_err();
        assert!(error.contains(reason), "{text:?}: {error}");
    }
}
