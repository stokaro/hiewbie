//! Generated PE import records, COFF provenance, and offline CodeView metadata.

use std::{fs, process::Command};

#[path = "../../../tests/fixtures/pe_loader.rs"]
mod fixture;

#[test]
fn pe_loader_cli_reports_thunks_dependencies_and_external_debug_references() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loader.exe");
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .args(args)
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let mut sample = fixture::image(64, false);
    fs::write(&path, &sample).unwrap();
    let imports = run(&["--imports"]);
    assert!(imports.contains("import named_symbol"));
    assert!(imports.contains("import #17"));
    assert!(imports.contains("FO 0000000000000420+8"));
    assert!(imports.contains("pointer slot VA 0000000000401250"));
    let symbols = run(&["--symbols"]);
    assert!(symbols.contains("dependency forward.dll"));
    assert!(symbols.contains("bound forwarder from probe.dll"));
    assert!(symbols.contains("symbol absolute_long_symbol"));
    let structures = run(&["--structures"]);
    assert!(structures.contains("PE.COFF.SymbolTable"));
    assert!(structures.contains("12345678-ABCD-1357-2468-010203040506"));
    assert!(structures.contains("external symbols not loaded"));
    assert!(structures.contains("unknown CodeView signature"));
    fixture::dword(&mut sample, fixture::DELAY, 2);
    fs::write(&path, &sample).unwrap();
    let imports = run(&["--imports"]);
    assert!(imports.contains("reserved attributes in PE delay import descriptor"));
    assert!(imports.contains("dependency forward.dll"));
    assert!(!imports.contains("import named_symbol"));
    assert!(run(&["--symbols"]).contains("symbol absolute_long_symbol"));
    assert!(run(&["--dump", "--offset", "0x300"]).contains("02 00 00 00"));
    assert_eq!(fs::read(&path).unwrap(), sample);
}
