use crate::read::MAX_FIELDS;
use crate::{Outcome, Source, Tree, View, read, schema, yaml};

struct Bytes<'a>(&'a [u8]);

impl Source for Bytes<'_> {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&self, at: u64, into: &mut [u8]) -> bool {
        let part = usize::try_from(at)
            .ok()
            .and_then(|at| self.0.get(at..)?.get(..into.len()));
        part.map(|part| into.copy_from_slice(part)).is_some()
    }
}

fn tree(description: &str, bytes: &[u8]) -> Tree {
    read(&schema(description).unwrap(), &Bytes(bytes))
}

/// `path type value @offset+length` of every field.
fn lines(tree: &Tree) -> Vec<String> {
    tree.fields
        .iter()
        .map(|field| {
            let place = match field.span {
                Some((at, len)) => format!("@{at:X}+{len:X}"),
                None => "-".into(),
            };
            format!("{} {} {place} {}", field.path, field.kind, field.value)
        })
        .collect()
}

/// A parcel: a made-up format with one field of each kind.
const PARCEL: &str = include_str!("../tests/parcel.ksy");

fn parcel() -> Vec<u8> {
    let mut bytes = b"PARC".to_vec();
    bytes.extend([1, 0, 2, 0]); // version 1, two items
    bytes.extend([0x12, 0x34]); // big-endian number
    bytes.push(0b1010_0110); // a flag, a number of 3 bits and one of 4
    // A note of 6 bytes with its number inside.
    bytes.extend([1, 0, 6, 0]);
    bytes.extend([0xFE, 0xFF]);
    bytes.extend(b"hi\0\0");
    // A block of 4 bytes whose type has no case.
    bytes.extend([9, 0, 4, 0, 0xDE, 0xAD, 0xBE, 0xEF]);
    bytes.extend(b"end\0");
    bytes.extend([3, 2, 1, 0, 7]);
    bytes
}

#[test]
fn nested_and_repeated_fields_have_their_exact_bytes() {
    let tree = tree(PARCEL, &parcel());
    assert_eq!(tree.outcome, Outcome::Complete);
    let expected = "\
_root parcel @0+25 
magic bytes @0+4 50 41 52 43
version u2le @4+2 1
count u2le @6+2 2
number u2be @8+2 4660 (0x1234)
flag b1 @A+1 true
small b3 @A+1 2
mode b4:modes @A+1 fast (6)
items item[] @B+12 2 elements
items[0] item @B+A 
items[0].code u2le:codes @B+2 note (1)
items[0].len u2le @D+2 6
items[0].body note @F+6 
items[0].body.signed s2le @F+2 -2
items[0].body.text str(ASCII) @11+4 \"hi\"
items[0].end value - 12 (0xC)
items[1] item @15+8 
items[1].code u2le:codes @15+2 9, without a name
items[1].len u2le @17+2 4
items[1].body bytes @19+4 DE AD BE EF
items[1].end value - 8
name str(ASCII) @1D+4 \"end\"
down u1[] @21+4 4 elements
down[0] u1 @21+1 3
down[1] u1 @22+1 2
down[2] u1 @23+1 1
down[3] u1 @24+1 0
first_text str(ASCII) @11+2 \"hi\"
total value - 10 (0xA)";
    let shown = lines(&tree);
    for (shown, expected) in shown.iter().zip(expected.lines()) {
        assert_eq!(shown.trim_end(), expected.trim_end());
    }
    assert_eq!(shown.len(), expected.lines().count());
}

/// The value of one field, by its path.
fn value<'a>(tree: &'a Tree, path: &str) -> &'a str {
    let field = tree.fields.iter().find(|field| field.path == path);
    &field.unwrap_or_else(|| panic!("no {path}")).value
}

fn incomplete(tree: &Tree) -> &str {
    match &tree.outcome {
        Outcome::Incomplete(reason) => reason,
        Outcome::Complete => panic!("the reading is complete"),
    }
}

#[test]
fn a_short_file_keeps_the_fields_before_the_end() {
    let bytes = parcel();
    let whole = lines(&tree(PARCEL, &bytes));
    // Every shorter file ends with an error and never shows a wrong field.
    for len in 0..0x25 {
        let tree = tree(PARCEL, &bytes[..len]);
        assert!(matches!(tree.outcome, Outcome::Incomplete(_)), "{len}");
        for field in tree.fields.iter().filter(|field| !field.wrong) {
            if let Some((at, size)) = field.span {
                assert!(at + size <= len as u64, "{len}: {field:?}");
            }
        }
        let magic = lines(&tree).get(1).cloned();
        if len >= 4 {
            assert_eq!(magic.as_ref(), Some(&whole[1]));
        }
    }
    let tree = tree(PARCEL, &bytes[..0x12]);
    assert_eq!(
        incomplete(&tree),
        "items[0].body: needs 6 bytes at F, and 3 are left"
    );
    let wrong: Vec<_> = tree.fields.iter().filter(|field| field.wrong).collect();
    assert_eq!(wrong[0].path, "items[0].body");
}

#[test]
fn wrong_contents_and_values_stop_the_reading_at_their_field() {
    let mut bytes = parcel();
    bytes[1] = b'X';
    let broken = tree(PARCEL, &bytes);
    assert_eq!(incomplete(&broken), "magic: expected 50 41 52 43");
    assert_eq!(broken.fields[1].span, Some((0, 4)));
    let mut bytes = parcel();
    bytes[4] = 2;
    let broken = tree(PARCEL, &bytes);
    assert_eq!(incomplete(&broken), "version: 2 is not valid here");
    assert!(!broken.fields.iter().any(|field| field.path == "count"));
}

#[test]
fn checks_and_expressions_follow_the_description() {
    let description = "
meta: {id: sums, endian: be, bit-endian: le}
seq:
  - {id: a, type: u1, valid: {min: 1, max: 9}}
  - {id: b, type: s1, valid: {any-of: [-1, -2]}}
  - {id: low, type: b3}
  - {id: high, type: b13}
  - {id: f, type: f4}
  - {id: wide, type: str, size: 4, encoding: UTF-16LE}
  - {id: text, type: str, size: 2, encoding: ASCII, valid: {expr: '_ == \"42\"'}}
  - {id: sub, type: 'pair(a * 2, text)', size: 3}
  - {id: tail, size-eos: true}
instances:
  down: {value: '-7 / 2'}
  rest: {value: '-7 % 3'}
  bits: {value: '(a << 4 | 0b1) ^ 0x10 & 0xFF'}
  logic: {value: 'not (a == 1) or b < 0 and true'}
  number: {value: 'text.to_i + text.to_i(16)'}
  joined: {value: '\"<\" + text.reverse + \">\" + a.to_s'}
  ends: {value: 'tail.first + tail.last + tail[1] + tail.size'}
  list: {value: '[3, 9, 2].max - [3, 9, 2].min'}
  same: {value: 'tail == [1, 2, 3]'}
  place: {value: '_io.size - _io.pos + (_io.eof ? 100 : 0)'}
  again: {pos: 2, type: u2le}
  inner: {io: sub._io, pos: 1, type: u1}
types:
  pair:
    params: [{id: factor, type: u1}, {id: name, type: str}]
    seq:
      - {id: one, type: u1}
    instances:
      product: {value: one * factor + name.length + _parent.a + _root.a}
";
    let mut bytes = vec![5, 0xFE, 0b1011_0101, 0x01, 0x3F, 0xC0, 0, 0];
    bytes.extend([b'O', 0, b'k', 0]);
    bytes.extend(b"42");
    bytes.extend([7, 8, 9]);
    bytes.extend([1, 2, 3]);
    let tree = tree(description, &bytes);
    assert_eq!(tree.outcome, Outcome::Complete, "{:#?}", lines(&tree));
    for (path, expected) in [
        ("b", "-2"),
        ("low", "5"),
        ("high", "54 (0x36)"),
        ("f", "1.5"),
        ("wide", "\"Ok\""),
        ("sub.one", "7"),
        ("sub.product", "82 (0x52)"),
        ("down", "-4"),
        ("rest", "2"),
        ("bits", "65 (0x41)"),
        ("logic", "true"),
        ("number", "108 (0x6C)"),
        ("joined", "\"<24>5\""),
        ("ends", "9"),
        ("list", "7"),
        ("same", "true"),
        ("place", "100 (0x64)"),
        ("again", "437 (0x1B5)"),
        ("inner", "8"),
    ] {
        assert_eq!(value(&tree, path), expected, "{path}");
    }
}

#[test]
fn a_description_cannot_run_without_end() {
    // A list of elements without bytes.
    let empty = "
meta: {id: a}
seq: [{id: list, type: nothing, repeat: eos}]
types: {nothing: {}}";
    let tree_of = |text: &str| tree(text, &[0; 64]);
    assert_eq!(
        incomplete(&tree_of(empty)),
        "list: an element without bytes repeats up to the end"
    );
    // A structure inside itself, a value that needs itself, and many fields.
    let inside = "
meta: {id: a}
seq: [{id: again, type: a}]";
    assert!(incomplete(&tree_of(inside)).ends_with("structures inside each other"));
    let circle = "
meta: {id: a}
instances: {one: {value: two}, two: {value: one + 1}}";
    assert!(incomplete(&tree_of(circle)).contains("needs itself"));
    let long = "
meta: {id: a}
seq: [{id: list, type: u1, repeat: expr, repeat-expr: 1 << 40}]";
    let many = tree(long, &vec![0; 2 * MAX_FIELDS]);
    assert_eq!(many.fields.len(), MAX_FIELDS);
    assert!(incomplete(&many).contains("only the first 16384 fields"));
    // Sizes outside the file, and numbers that no size can have.
    for (size, reason) in [
        ("0xFFFF_FFFF_FFFF_FFFF", "needs 18446744073709551615 bytes"),
        ("-1", "-1 cannot be a size"),
        ("1 << 63 << 63 << 63", "a number is too large"),
        ("1 / 0", "a division by zero"),
        ("missing", "a has no field missing"),
    ] {
        let text = format!("meta: {{id: a}}\nseq: [{{id: x, size: '{size}'}}]");
        let reason_found = tree_of(&text);
        assert!(incomplete(&reason_found).contains(reason), "{size}");
    }
}

#[test]
fn a_wrong_description_is_refused_with_its_line() {
    for (text, reason) in [
        ("", "the file is empty"),
        ("meta:\n  id: a\n\tendian: le", "line 3: a tab"),
        ("meta:\n  id: a\n  id: b", "line 3: id is there twice"),
        ("seq:\n  - id: a\n    type: u4\n   size: 1", "line 4"),
        (
            "seq:\n  - id: a\n    process: zlib\n    size: 1",
            "line 3: process is not supported",
        ),
        (
            "meta:\n  imports:\n    - other",
            "imports are not supported",
        ),
        (
            "meta:\n  endian:\n    switch-on: a",
            "line 3: a byte order that depends",
        ),
        ("seq:\n  - id: a\n    type: u3", "there is no type u3"),
        ("seq:\n  - id: a", "line 2: a needs a size or a terminator"),
        ("seq:\n  - id: a b\n    type: u1", "cannot be a name"),
        (
            "seq:\n  - id: a\n    size: 1 +",
            "line 3: the expression ends too early",
        ),
        ("seq:\n  - id: a\n    size: (1", "line 3: expected )"),
        ("seq:\n  - id: a\n    size: &x 1", "line 3: anchors"),
        (
            "seq:\n  - id: a\n    type: u1\n    enum: no",
            "there is no enum no",
        ),
        ("seq: [1, 2", "line 1: a bracket is not closed"),
        ("a: 1\n---\nb: 2", "a second document"),
    ] {
        let error = schema(text).err().unwrap_or_default();
        assert!(error.contains(reason), "{text:?}: {error:?}");
    }
    let deep = (0..200).fold(String::new(), |text, depth| {
        format!("{text}{}a:\n", " ".repeat(depth))
    });
    assert!(schema(&deep).unwrap_err().contains("levels"));
    assert!(schema(&format!("seq: [{{id: a, size: '{}1'}}]", "(".repeat(500))).is_err());
}

#[test]
fn yaml_has_the_forms_of_real_descriptions() {
    let node = yaml::parse(
        "# first\nmeta:\n  title: A \"quoted\" word # comment\n  url: http://a.b/#c\nlist:\n- 1\n- - 2\n  - 3\n- key: 'it''s'\n  other: \"\\x41\\n\"\ntext: |\n  one\n    # two\n\n  three\nfold: >-\n  a\n  b\nplain: first\n  second\nflow: {a: [1, 'x, y'], b: {c: d}}\nempty:\n",
    )
    .unwrap();
    let text = |path: &[&str]| {
        let found = path.iter().try_fold(&node, |node, key| node.get(key));
        found.unwrap().text().unwrap().to_owned()
    };
    assert_eq!(text(&["meta", "title"]), "A \"quoted\" word");
    assert_eq!(text(&["meta", "url"]), "http://a.b/#c");
    assert_eq!(text(&["text"]), "one\n  # two\n\nthree");
    assert_eq!(text(&["fold"]), "a b");
    assert_eq!(text(&["plain"]), "first second");
    assert_eq!(text(&["flow", "b", "c"]), "d");
    let list = node.get("list").unwrap().list().unwrap();
    assert_eq!(list[1].list().unwrap()[1].text(), Ok("3"));
    assert_eq!(list[2].get("key").unwrap().text(), Ok("it's"));
    assert_eq!(list[2].get("other").unwrap().text(), Ok("A\n"));
    let flow = node.get("flow").unwrap().get("a").unwrap();
    assert_eq!(flow.list().unwrap()[1].text(), Ok("x, y"));
    assert_eq!(node.get("empty").unwrap().data, yaml::Data::Null);
}

#[test]
fn a_report_has_offsets_of_the_document_and_the_page_of_the_cursor() {
    let mut view = View::new(tree(PARCEL, &parcel()), 0x1000);
    let report = view.report();
    assert!(report.starts_with("M 29 fields\n"), "{report}");
    assert!(report.contains(
        "G 4117 2       code = 9, without a name\nD items[1].code u2le:codes 9, without a name\n"
    ));
    assert!(report.contains("V       end = 8\nD items[1].end value 8\n"));
    view.turn(true);
    assert_eq!(view.report(), report);

    let long = "
meta: {id: a}
seq: [{id: list, type: u1, repeat: eos}]";
    let mut view = View::new(tree(long, &[7; 1000]), 0x1000);
    assert!(view.report().starts_with("M 1002 fields  n/p Page 1/3\n"));
    view.go(0x1000 + 500);
    let report = view.report();
    assert!(report.starts_with("M 1002 fields  n/p Page 2/3\n"));
    assert!(report.contains("G 4596 1     list[500] = 7\nD list[500] u1 7\n"));
    // A place outside the fields does not turn the page.
    view.go(0);
    assert_eq!(view.report(), report);
    view.turn(false);
    assert!(view.report().contains("Page 1/3"));

    // The reason is on the field and in the message, and text stays text.
    let broken = View::new(tree(PARCEL, b"PAR"), 0).report();
    assert!(
        broken.starts_with("M Incomplete: magic: needs 4 bytes at 0, and 3 are left\n"),
        "{broken}"
    );
    assert!(broken.contains("S 2 "), "{broken}");
    let text = "
meta: {id: a, encoding: UTF-8}
seq: [{id: x, type: str, size-eos: true}]";
    let report = View::new(tree(text, "a\nG 0 1 b\u{202e}".as_bytes()), 0).report();
    assert!(report.contains("x = \"a\\nG 0 1 b?\"\n"), "{report}");
}
