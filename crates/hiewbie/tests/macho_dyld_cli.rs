//! Native loader inventory and bounded raw fallback against generated files.

use std::{fs, process::Command};

#[path = "../../../tests/fixtures/macho_dyld.rs"]
mod fixture;

#[test]
fn dyld_records_list_checked_slots_and_separate_structure_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dyld");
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
    let mut bytes = fixture::modern(6);
    fs::write(&path, &bytes).unwrap();
    let imports = run(&["--imports"]);
    assert!(imports.contains("import _target"));
    assert!(imports.contains("Record: FO 0000000000000800+8"));
    assert!(imports.contains("pointer slot VA 0000000100000800"));
    let exports = run(&["--exports"]);
    assert!(exports.contains("reexport of _x"));
    assert!(exports.contains("resolver offset 0x410"));
    let structures = run(&["--structures"]);
    assert!(structures.contains("LC_DYLD_EXPORTS_TRIE export trie"));
    assert!(structures.contains("0000000000000A00"));
    bytes[fixture::EXPORT + 7] = 0;
    fs::write(&path, &bytes).unwrap();
    assert!(run(&["--symbols"]).contains("export trie cycle"));
    assert!(run(&["--imports"]).contains("import _target"));
    assert!(run(&["--dump", "--offset", "0xA00"]).contains("00 03 5F 64 65 66"));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let bytes = fixture::chained_zlib_pool(1);
    fs::write(&path, &bytes).unwrap();
    let imports = run(&["--imports"]);
    assert_eq!(imports.matches("import _target").count(), 2);
    assert!(imports.contains("Record: FO 0000000000000800+8"));
    assert!(imports.contains("Record: FO 0000000000000B40+4"));
    let symbols = run(&["--symbols"]);
    assert!(symbols.contains("Zlib chained symbol pool"));
    assert!(symbols.contains("Record: FO 0000000000000B44+12"));
    assert!(symbols.contains("decoded 10 bytes"));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let bytes = fixture::chained_zlib_pool(0x5678);
    fs::write(&path, &bytes).unwrap();
    let imports = run(&["--imports"]);
    assert_eq!(imports.matches("import Import #0").count(), 2);
    assert!(imports.contains("Record: FO 0000000000000800+8"));
    assert!(imports.contains("Record: FO 0000000000000B40+4"));
    assert!(imports.contains("name unavailable at symbol-pool index 0x2"));
    assert!(!imports.contains("import _target"));
    let symbols = run(&["--symbols"]);
    assert!(symbols.contains("Opaque chained symbol pool"));
    assert!(symbols.contains("Record: FO 0000000000000B44+12"));
    assert!(symbols.contains("unsupported Mach-O chained symbol pool encoding"));
    assert!(run(&["--dump", "--offset", "0xB44"]).contains("78 9C AB 60"));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let bytes = fixture::segmented();
    fs::write(&path, &bytes).unwrap();
    let symbols = run(&["--symbols"]);
    assert!(symbols.contains("Record: FO 0000000000000800+8; LC_DYLD_CHAINED_FIXUPS"));
    assert!(symbols.contains("VA 0000000100009028; file FO 0000000000001028"));
    assert!(symbols.contains("Record: FO 000000000000080C+8; LC_DYLD_CHAINED_FIXUPS"));
    assert!(symbols.contains("authenticated key 2, diversity 0x1234, address diversity true"));
    assert!(symbols.contains("segment 1, offset 0x30; preferred rebase target 0x100009030"));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let bytes = fixture::threaded();
    fs::write(&path, &bytes).unwrap();
    let imports = run(&["--imports"]);
    assert_eq!(imports.matches("import _threaded").count(), 3);
    assert!(imports.contains("Record: FO 0000000000000C11+1; LC_DYLD_INFO_ONLY"));
    assert!(imports.contains("Record: FO 0000000000001800+8; LC_DYLD_INFO_ONLY"));
    assert!(imports.contains("pointer slot VA 0000000100001800"));
    assert!(imports.contains("table addend -6; pointer addend -3; runtime value unavailable"));
    let symbols = run(&["--symbols"]);
    assert!(symbols.contains("VA 0000000100000400; file FO 0000000000000400"));
    assert!(symbols.contains("authenticated key 2, diversity 0x1234, address diversity true"));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}
