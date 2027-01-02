use super::*;

/// The form that `ScanItemModel::_toJSON` of XScanEngine f98cd3d writes. The
/// findings are made up.
const PRINTED: &str = r#"[!] Heuristic scan is disabled
{
    "detects": [
        {
            "filetype": "PE64",
            "info": "",
            "offset": "0",
            "parentfilepart": "Header",
            "size": "4096",
            "values": [
                {"info": "C", "name": "Compiler A", "string": "Compiler: Compiler A(1.2)[C]", "type": "Compiler", "version": "1.2"},
                {"info": "", "name": "Packer B", "string": "(Heur)Packer: Packer B", "type": "Packer", "version": ""},
                {
                    "filetype": "Binary", "info": "", "offset": "3072", "parentfilepart": "Overlay", "size": "1024",
                    "values": [
                        {"info": "", "name": "zlib", "string": "Format: zlib", "type": "Format", "version": ""},
                        {
                            "filetype": "ELF64", "info": "a.so", "offset": "16", "parentfilepart": "Stream", "size": "9000",
                            "values": [{"info": "", "name": "gcc", "string": "Compiler: gcc", "type": "Compiler", "version": ""}]
                        }
                    ]
                }
            ]
        }
    ]
}

"#;

#[test]
fn parts_lead_to_their_bytes_and_findings_keep_the_words_of_the_program() {
    let findings = Findings::read(PRINTED, 4096).unwrap();
    assert_eq!(
        findings.report(),
        "G 0 4096 PE64\nS 0 4 heading\n\
         V   Compiler: Compiler A(1.2)[C]\n\
         V   (Heur)Packer: Packer B\nS 0 24 dim\n\
         G 3072 1024   Binary in Overlay\nS 0 19 heading\n\
         V     Format: zlib\n\
         V     ELF64 in Stream (a.so), 9000 bytes\nS 0 38 heading\n\
         V       Compiler: gcc\n\
         M 4 findings, 1 of them guesses\n"
    );
    // A file that is shorter than the program says has no such places.
    let report = Findings::read(PRINTED, 4095).unwrap().report();
    assert!(report.starts_with("V PE64, 4096 bytes\n"), "{report}");
    assert!(!report.contains("G "), "{report}");
}

#[test]
fn the_form_of_older_versions_has_no_places() {
    let old = r#"{"detects":[{"filetype":"PE32","parentfilepart":"Header","values":[
        {"info":"","name":"Linker","type":"Linker","version":"6.0"}]}]}"#;
    assert_eq!(
        Findings::read(old, 100).unwrap().report(),
        "V PE32\nS 0 4 heading\nV   Linker: Linker(6.0)\nM 1 finding\n"
    );
    let empty = r#"{"detects": []}"#;
    assert_eq!(
        Findings::read(empty, 1).unwrap().report(),
        "M diec found nothing\n"
    );
}

#[test]
fn another_output_is_an_error_with_a_reason() {
    for (printed, expected) in [
        ("", "diec printed nothing"),
        (
            "\nCannot load database: /x\u{1b}[31m\n",
            "diec: Cannot load database: /x [31m",
        ),
        ("{\"detects\": [", "diec: {\"detects\": ["),
        ("{\"detects\": [}", "cannot be read"),
        ("{}", "without the list `detects`"),
        ("{\"detects\": [{}]}", "without a list of `values`"),
        (
            "{\"detects\": [{\"values\": [{}]}]}",
            "a finding without a name",
        ),
    ] {
        let error = Findings::read(printed, 10).unwrap_err();
        assert!(error.contains(expected), "{printed:?}: {error}");
    }
}

#[test]
fn hostile_output_stays_within_the_limits_of_a_report() {
    let finding = format!(r#"{{"string":"Name: {}\n\u202eX"}}"#, "x".repeat(500));
    let many = vec![finding; 9_000].join(",");
    let printed = format!(r#"{{"detects":[{{"values":[{many}]}}]}}"#);
    let report = Findings::read(&printed, 10).unwrap().report();
    assert!(report.len() < 256 * 1024, "{}", report.len());
    assert!(report.contains(" more rows\n") && report.ends_with("M 9000 findings\n"));
    assert!(
        report
            .lines()
            .all(|line| line.chars().count() <= MAX_ROW + 12)
    );
    // Offsets that do not fit into a number, and parts of parts of parts.
    let far = r#"{"detects":[{"offset":"18446744073709551615","size":"2","values":[]}]}"#;
    assert!(
        Findings::read(far, u64::MAX)
            .unwrap()
            .report()
            .starts_with("V , 2 bytes\n")
    );
    let (open, close) = (r#"{"values":["#.repeat(6), "]}".repeat(6));
    let deep = format!(r#"{{"detects":[{open}{{"string":"end"}}{close}]}}"#);
    assert!(Findings::read(&deep, 1).unwrap().report().contains("end"));
}
