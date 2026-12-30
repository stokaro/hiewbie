use super::*;

struct File(Vec<u8>);

impl Source for File {
    fn document(&self) -> Span {
        Span {
            offset: 0,
            len: self.0.len() as u64,
        }
    }

    fn read(&self, at: u64, part: &mut [u8]) -> bool {
        part.copy_from_slice(&self.0[at as usize..][..part.len()]);
        true
    }
}

fn open(input: &str) -> Index {
    browse(&File(input.as_bytes().to_vec()), "view text\n")
}

const SOURCE: &str = include_str!("../../../tests/fixtures/gpu/source.ptx");

#[test]
fn extracted_source_uses_byte_positions_and_local_labels() {
    let source = SOURCE.replace('\n', "\r\n") + "\0";
    let view = open(&source);
    let mut jumps = Vec::new();
    for (span, text) in &view.rows {
        if let Some(span) = span {
            let at = span.offset as usize;
            let name = &source[at..at + span.len as usize];
            if text.contains("->") {
                assert_eq!(name, "done");
                jumps.push(at);
            } else {
                assert!(text.contains(name), "{text} misses {name}");
            }
        }
    }
    assert_eq!(
        jumps,
        [
            source.find("done:").unwrap(),
            source.rfind("done:").unwrap()
        ]
    );
    let mut index = view;
    let report = index.render(0);
    for expected in [
        ".func  external",
        "returns",
        ".func  prototype",
        ".entry  body",
        ".func  body",
    ] {
        assert!(report.contains(expected), "{report}");
    }
    for bogus in ["impostor", "phantom", "bogus", "lost"] {
        assert!(!report.contains(bogus), "{report}");
    }
}

#[test]
fn partial_or_ambiguous_names_never_become_destinations() {
    for source in [
        "text .version 8.0 .target sm_90",
        ".version 8.0",
        ".target sm_90",
        ".version 8.0 .target sm_x",
        ".version 8.0 .target sm_90 .address_size 16",
    ] {
        let view = open(&format!("{source} .entry fake() {{}}"));
        assert_eq!(view.rows.len(), 1);
        assert!(view.rows[0].0.is_none() && view.rows[0].1.starts_with("At byte"));
    }
    let source = ".version 7.8 .target sm_80 .entry f(){l: l: bra l;} .func g(){bra l;}";
    let view = open(source);
    assert_eq!(
        view.rows
            .iter()
            .filter(|(s, t)| s.is_none() && t.ends_with("bra ? l"))
            .count(),
        2
    );
}

#[test]
fn incomplete_syntax_reports_the_offending_byte_and_keeps_complete_rows() {
    for suffix in [".entry x(", ".func f() {", "/*", "\"abc\\"] {
        let source = format!("{SOURCE}{suffix}");
        let at = if suffix.starts_with('.') {
            source.len()
        } else {
            SOURCE.len()
        };
        let report = open(&source).render(0);
        assert!(report.contains("clear"), "{report}");
        assert!(report.contains(&format!("At byte {at:08X}")), "{report}");
    }
}

#[test]
fn reads_across_64_kib_and_bounds_work() {
    let input = format!("/*{}*/{SOURCE}", "x".repeat(65534));
    let mut index = open(&input);
    assert!(index.render(0).contains("clear"));
    assert!(
        open(&"x".repeat(MAX_BYTES + 1))
            .render(0)
            .contains("512 KiB")
    );
    let many = format!(
        ".version 8.0 .target sm_90 .func f() {{ {} }}",
        "x: ".repeat(33000)
    );
    let mut view = open(&many);
    assert!(view.render(0).contains("Index limited"));
    assert!(view.render(110).contains("Page 2/"));
}
