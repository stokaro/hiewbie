//! `--compare`: the differences of two files.

use std::fs;
use std::process::{Command, Output};

use serde_json::Value;

fn run(files: &[(&str, &[u8])], arguments: &[&str]) -> Output {
    let folder = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        fs::write(folder.path().join(name), bytes).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .current_dir(folder.path())
        .arg("--compare")
        .args(arguments)
        .output()
        .unwrap();
    for (name, bytes) in files {
        assert_eq!(fs::read(folder.path().join(name)).unwrap(), *bytes);
    }
    output
}

fn text(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// The right file from the left one and the report, as another program would do it.
fn rebuilt(left: &[u8], report: &Value) -> Vec<u8> {
    let bytes = |digits: &Value| -> Vec<u8> {
        let digits = digits.as_str().unwrap();
        (0..digits.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
            .collect()
    };
    let mut result = Vec::new();
    let mut at = 0;
    for item in report["differences"].as_array().unwrap() {
        let start = item["left_offset"].as_u64().unwrap() as usize;
        result.extend(&left[at..start]);
        assert_eq!(item["right_offset"].as_u64().unwrap(), result.len() as u64);
        let (removed, added) = (bytes(&item["left"]), bytes(&item["right"]));
        assert_eq!(&left[start..start + removed.len()], removed);
        result.extend(added);
        at = start + removed.len();
    }
    result.extend(&left[at..]);
    result
}

#[test]
fn a_report_has_both_offsets_and_gives_the_other_file() {
    let left: Vec<u8> = (0..=255).cycle().take(200_000).collect();
    // 300 bytes came in at 1000h, 40 went away at 8000h, and two changed.
    let mut right = left.clone();
    right.splice(0x8000..0x8028, []);
    right.splice(0x1000..0x1000, vec![0xCC; 300]);
    right[0x10] ^= 0xFF;
    let last = right.len() - 1;
    right[last] ^= 0xFF;
    let files: &[(&str, &[u8])] = &[("left.bin", &left), ("right.bin", &right)];
    let output = run(
        files,
        &[
            "--json",
            "left.bin",
            "right.bin",
            "--anchor",
            "0:0",
            "--anchor",
            "1000:112C",
            "--anchor",
            "32808t:33068t",
        ],
    );
    let report: Value = serde_json::from_str(&text(&output)).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["complete"], true);
    assert_eq!(report["left"]["length"], 200_000);
    assert_eq!(report["right"]["path"], "right.bin");
    assert_eq!(report["left"]["sha256"].as_str().unwrap().len(), 64);
    let kinds: Vec<_> = report["differences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().unwrap(),
                item["left_offset"].as_u64().unwrap(),
                item["right_offset"].as_u64().unwrap(),
                item["length"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("changed", 0x10, 0x10, 1),
            ("right-only", 0x1000, 0x1000, 300),
            ("left-only", 0x8000, 0x812C, 40),
            ("changed", 199_999, 200_259, 1),
        ]
    );
    assert_eq!(rebuilt(&left, &report), right);

    // Without anchors nearly everything differs behind the insertion, and the report
    // still gives the other file.
    let output = run(files, &["--json", "left.bin", "right.bin"]);
    let report: Value = serde_json::from_str(&text(&output)).unwrap();
    assert!(report["differences"].as_array().unwrap().len() > 1);
    assert_eq!(rebuilt(&left, &report), right);
}

#[test]
fn align_finds_the_inserted_and_removed_bytes() {
    let left: Vec<u8> = (0..4096u32)
        .flat_map(|number| number.wrapping_mul(0x9E37_79B9).to_le_bytes())
        .collect();
    let mut right = left.clone();
    right.drain(0x2000..0x2030);
    right.splice(0x400..0x400, [0xEE; 32]);
    let files: &[(&str, &[u8])] = &[("old", &left), ("new", &right)];
    assert_eq!(
        text(&run(files, &["--align", "old", "new"]))
            .lines()
            .last()
            .unwrap(),
        "2 differences: 0 bytes changed, 48 only left, 32 only right"
    );
    let report: Value =
        serde_json::from_str(&text(&run(files, &["old", "--align", "--json", "new"]))).unwrap();
    assert_eq!(
        report["anchors"],
        serde_json::json!([[0x400, 0x420], [0x2030, 0x2020]])
    );
    assert_eq!(rebuilt(&left, &report), right);
}

#[test]
fn the_text_names_each_difference() {
    let files: &[(&str, &[u8])] = &[("a", b"0123456789"), ("b", b"0X23456789+")];
    assert_eq!(
        text(&run(files, &["a", "b"])),
        "a -> b\n\
         \x20 00000001  00000001  changed         1  31 -> 58\n\
         \x20 0000000A  0000000A  right-only      1  2B\n\
         2 differences at equal offsets: 1 bytes changed, 0 only left, 1 only right\n"
    );
    assert_eq!(
        text(&run(files, &["a", "a"])),
        "a -> a\nNo differences in 10 bytes\n"
    );
}

#[test]
fn a_request_without_two_files_or_with_wrong_anchors_is_refused() {
    let files: &[(&str, &[u8])] = &[("a", b"0123"), ("b", b"0123")];
    for (arguments, message) in [
        (&["a"][..], "exactly two files"),
        (&["a", "b", "a"], "exactly two files"),
        (&["a", "missing"], "cannot open missing"),
        (&["a", "b", "--both"], "does not accept --both"),
        (&["a", "b", "--anchor"], "requires LEFT:RIGHT"),
        (&["a", "b", "--anchor", "12"], "as LEFT:RIGHT, not 12"),
        (&["a", "b", "--anchor", "1:-1"], "as LEFT:RIGHT, not 1:-1"),
        (&["a", "b", "--anchor", "1:x"], "as LEFT:RIGHT, not 1:x"),
        (&["a", "b", "--anchor", "0:4"], "--anchor 0:4: "),
        (
            &["a", "b", "--anchor", "1:2", "--anchor", "2:1"],
            "--anchor 2:1 crosses another anchor",
        ),
    ] {
        let output = run(files, arguments);
        assert!(!output.status.success() && output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{arguments:?}: {error}");
    }
}
