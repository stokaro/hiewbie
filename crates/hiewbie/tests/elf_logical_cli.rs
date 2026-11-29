//! Read-only logical ELF CLI inspection, provenance, and raw fallback.

use std::{fs, process::Command};

#[path = "../../../tests/fixtures/elf_compression.rs"]
mod fixture;

#[test]
fn native_cli_prints_logical_offsets_separately_from_raw_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("compressed.o");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .args(args)
            .arg(&path)
            .output()
            .unwrap()
    };
    for encoding in [
        fixture::Encoding::Zlib,
        fixture::Encoding::Zstd,
        fixture::Encoding::Gnu,
    ] {
        let original = fixture::elf(64, true, encoding, true);
        fs::write(&path, &original).unwrap();
        let output = run(&["--elf-section", "1"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("read-only logical bytes"));
        assert!(text.contains("compression header FO 0000000000000180"));
        assert!(text.contains("L +00000000  45 4C 46 20 44 41 54 41 11 22 33 44"));
        assert!(
            !run(&["--elf-section", "1", "--section-page", "2"])
                .status
                .success()
        );
        assert!(
            !run(&["--elf-section", "1", "--offset", "0"])
                .status
                .success()
        );
        let output = run(&["--symbols"]);
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("decoded symbol entry in section[4]"));
        assert!(text.contains("decoded target in section[1] L+8+4"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}
