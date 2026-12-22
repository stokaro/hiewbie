//! Process-level symbol inspection checks use generated format fields.

use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

#[path = "../../../tests/fixtures/symbol_images.rs"]
mod fixtures;
#[path = "../../../tests/fixtures/aarch64_ilp32_imports.rs"]
mod ilp32;
#[path = "../../../tests/fixtures/pe_loader.rs"]
mod pe_loader;
use pe_loader::coff_auxiliary as coff;

#[test]
fn coff_auxiliary_records_are_printed_under_the_primary_symbol() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("coff-aux.exe");
    for bits in [32, 64] {
        let original = coff::image(bits, false);
        fs::write(&path, &original).unwrap();
        let symbols = text(invoke(&path, "--symbols"));
        assert!(symbols.contains("Parsed symbols (8)"));
        let file = symbols.find("[0] symbol .file").unwrap();
        let next = symbols.find("[1] symbol .text").unwrap();
        let group = &symbols[file..next];
        assert!(group.contains("Auxiliary [1] FO 0000000000000912+12"));
        assert!(group.contains(coff::FILE_NAME));
        assert!(group.contains("Auxiliary [3] FO 0000000000000936+12"));
        assert!(symbols.contains("Auxiliary [1] FO 000000000000095A+12; Section definition:"));
        assert!(symbols.contains("associated section 2, selection 5"));
        assert!(symbols.contains("Auxiliary [1] FO 00000000000009EA+12; Raw auxiliary record"));
        assert!(symbols.contains("VA 0000000000401040; file FO 0000000000000240"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn cli_keeps_the_final_symbol_and_bounded_auxiliaries_after_an_overrun() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("coff-overrun.exe");
    for bits in [32, 64] {
        let original = coff::with_partial_auxiliary_group(bits);
        fs::write(&path, &original).unwrap();
        let symbols = text(invoke(&path, "--symbols"));
        assert!(symbols.contains("Parsed symbols (8)"));
        let owner = &symbols[symbols.find("[7] symbol long_final_symbol").unwrap()..];
        assert!(owner.contains("file FO 0000000000000280"));
        assert!(owner.contains("Record: FO 0000000000000A0E+12"));
        assert!(owner.contains("Auxiliary [1] FO 0000000000000A20+12; Raw auxiliary record"));
        assert!(owner.contains("Auxiliary [2] FO 0000000000000A32+12; Raw auxiliary record"));
        assert!(owner.contains("Incomplete auxiliary group (2 stored)"));
        assert!(!symbols.contains("fakeaux"));
        assert!(!owner.contains("0000000000000A44"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

fn invoke(path: &Path, argument: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .arg(argument)
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn text(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.stdout.contains(&0x1b));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn cli_distinguishes_definition_import_slot_forwarder_and_source_records() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("symbols.exe");
    let bytes = fixtures::pe64();
    fs::write(&path, &bytes).unwrap();
    let imports = text(invoke(&path, "--imports"));
    assert!(imports.contains("Parsed imports (1)"));
    assert!(imports.contains("Library: demo.dll"));
    assert!(imports.contains(
        "pointer slot VA 0000000140001160 (not resolved external code); file FO 0000000000000360"
    ));
    assert!(imports.contains("Record: FO 0000000000000340+8"));
    assert!(!imports.contains("entry_symbol"));
    let exports = text(invoke(&path, "--exports"));
    assert!(exports.contains("Parsed exports (2)"));
    assert!(exports.contains("export entry_symbol"));
    assert!(exports.contains("VA 0000000140001000; file FO 0000000000000200"));
    assert!(exports.contains("other.forward"));
    assert!(exports.contains("Target: external export unresolved"));
    assert!(exports.contains("Record: FO 0000000000000444+4; forwarder to other.forward"));
    assert!(exports.contains("Forwarder string: FO 0000000000000490+E"));
    let all = text(invoke(&path, "--symbols"));
    assert!(all.contains("Parsed symbols (3)"));
    assert!(all.contains("Coverage notes"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cli_keeps_other_symbols_when_a_forwarder_has_no_terminator() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("unavailable-forwarder.exe");
    for bits in [32, 64] {
        let original = pe_loader::with_unterminated_forwarder(bits);
        fs::write(&path, &original).unwrap();
        let symbols = text(invoke(&path, "--symbols"));
        let start = symbols.find("export route").unwrap();
        let row = &symbols[start..];
        assert!(
            row.lines()
                .take(6)
                .any(|line| line.contains("Target: unavailable"))
        );
        assert!(row.contains("Record: FO 0000000000000744+4; forwarder string unavailable"));
        assert!(symbols.contains("export zulu"));
        assert!(symbols.contains("import named_symbol"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn cli_keeps_checked_pe_symbols_around_a_malformed_dll_descriptor() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("unavailable-import.exe");
    for bits in [32, 64] {
        let original = pe_loader::with_empty_ordinary_dll_name(bits);
        fs::write(&path, &original).unwrap();
        let symbols = text(invoke(&path, "--symbols"));
        for entry in [
            "import alpha_fn",
            "import omega_fn",
            "import named_symbol",
            "symbol local",
        ] {
            assert!(symbols.contains(entry), "{entry}: {symbols}");
        }
        let start = symbols
            .find("dependency <ordinary DLL descriptor 2>")
            .unwrap();
        let raw_entry = symbols[start..]
            .lines()
            .take(3)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(raw_entry.contains("Target: unavailable"), "{raw_entry}");
        assert!(
            raw_entry.contains("Record: FO 0000000000000714+14"),
            "{raw_entry}"
        );
        assert!(!symbols.contains("middle_fn"));
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn cli_symbol_output_is_bounded_and_escapes_names() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("bounded.exe");
    let mut bytes = fixtures::pe64();
    bytes[0x3a2..0x3aa].copy_from_slice(b"ex\x1b[31m\0");
    fs::write(&path, &bytes).unwrap();
    let output = text(invoke(&path, "--imports"));
    assert!(output.contains("31m"));
    assert!(!output.contains('\x1b'));
    // One hundred ordinal-only exports to the same real code byte.
    fixtures::put32(&mut bytes, 0x414, 100);
    fixtures::put32(&mut bytes, 0x418, 0);
    fixtures::put32(&mut bytes, 0x41c, 0x1300);
    for index in 0..100 {
        fixtures::put32(&mut bytes, 0x500 + index * 4, 0x1000);
    }
    fs::write(&path, &bytes).unwrap();
    let output = text(invoke(&path, "--exports"));
    assert!(output.contains("Parsed exports (100)"));
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("  ["))
            .count(),
        64
    );
    assert!(output.contains("36 additional exports omitted"));
}

#[test]
fn malformed_imports_report_checked_records_without_breaking_other_cli_views() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("malformed.exe");
    let mut bytes = fixtures::pe64();
    fixtures::put32(&mut bytes, 0x300, u32::MAX);
    fs::write(&path, &bytes).unwrap();
    // The address table still has the names.
    let symbols = text(invoke(&path, "--symbols"));
    assert!(
        symbols.contains("import external\n    Library: demo.dll"),
        "{symbols}"
    );
    assert!(symbols.contains("Coverage notes"));
    // A slot that holds an address of another image has no name.
    fixtures::put32(&mut bytes, 0x360, 0x8000_1234);
    fs::write(&path, &bytes).unwrap();
    let symbols = text(invoke(&path, "--symbols"));
    assert!(symbols.contains("dependency demo.dll"));
    assert!(symbols.contains("Record: FO 0000000000000300+14"));
    assert!(symbols.contains("export entry_symbol"));
    assert!(symbols.contains("Coverage notes"));
    assert!(text(invoke(&path, "--headers")).contains("Format: PE32+"));
    assert!(text(invoke(&path, "--dump")).starts_with("0000000000000000"));
    fs::write(&path, b"raw").unwrap();
    let raw = invoke(&path, "--imports");
    assert!(!raw.status.success());
    assert!(String::from_utf8_lossy(&raw.stderr).contains("no executable symbol tables"));
}

#[test]
fn sectionless_elf_cli_exposes_dependency_slot_and_raw_provenance() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sectionless.elf");
    let bytes = fixtures::sectionless_elf64();
    fs::write(&path, &bytes).unwrap();

    let imports = text(invoke(&path, "--imports"));
    assert!(imports.contains("Parsed imports (1)"), "{imports}");
    assert!(imports.contains("[0] libfixture.so; record FO 00000000000000C0+10"));
    assert!(imports.contains("import external"));
    assert!(imports.contains(
        "pointer slot VA 0000000000400300 (not resolved external code); file FO 0000000000000300"
    ));
    assert!(imports.contains("FO 0000000000000238+18"));
    assert!(imports.contains("relocation record FO 00000000000002D0+18"));
    assert!(!imports.contains("Library: libfixture.so"));

    let exports = text(invoke(&path, "--exports"));
    assert!(exports.contains("Parsed exports (1)"));
    assert!(exports.contains("export entry_symbol"));
    assert!(exports.contains("VA 0000000000400310; file FO 0000000000000310"));
    let structures = text(invoke(&path, "--structures"));
    assert!(structures.contains("Dynamic[0].DT_NEEDED"));
    assert!(structures.contains("Dynamic[9].DT_NULL"));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let mut corrupt = bytes;
    fixtures::put32(&mut corrupt, 0x2b4, u32::MAX);
    fs::write(&path, &corrupt).unwrap();
    let imports = text(invoke(&path, "--imports"));
    assert!(imports.contains("Parsed imports (0)"));
    assert!(imports.contains("No validated ELF hash establishes the dynamic symbol extent"));
    assert!(imports.contains("libfixture.so"));
    assert!(text(invoke(&path, "--headers")).contains("Format: ELF64"));
}

#[test]
fn sectionless_aarch64_ilp32_imports_report_slot_symbol_and_relocation_offsets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("aarch64-ilp32.elf");
    for big in [false, true] {
        let original = ilp32::sectionless(big);
        fs::write(&path, &original).unwrap();
        let imports = text(invoke(&path, "--imports"));
        assert!(imports.contains("Parsed imports (2)"), "{imports}");
        assert!(imports.contains("libfixture.so"));
        assert!(imports.contains("import core_call"));
        assert!(
            imports.contains(
                "slot VA 0000000000400300 (not resolved external code); file FO 0000000000000300"
            ),
            "{imports}"
        );
        assert!(imports.contains("Record: FO 00000000000001D0+10"));
        assert!(
            imports.contains("JUMP_SLOT pointer slot; relocation record FO 00000000000002B0+C")
        );
        assert!(imports.contains("import core_data"));
        assert!(imports.contains(
            "slot VA 00000000004002FC (not resolved external code); file FO 00000000000002FC"
        ));
        assert!(imports.contains("Record: FO 00000000000001E0+10"));
        assert!(imports.contains("GLOB_DAT pointer slot; relocation record FO 00000000000002A0+C"));
        assert_eq!(fs::read(&path).unwrap(), original);

        let shared = ilp32::with_shared_slot(big);
        fs::write(&path, &shared).unwrap();
        let imports = text(invoke(&path, "--imports"));
        assert!(imports.contains("import core_call"));
        assert!(imports.contains("import core_data"));
        assert!(imports.contains("relocation record FO 00000000000002A0+C"));
        assert!(imports.contains("relocation record FO 00000000000002B0+C"));
        assert_eq!(imports.matches("Target: unavailable").count(), 2);
        assert!(imports.contains("slot claimed by multiple symbols"));
        assert_eq!(fs::read(&path).unwrap(), shared);
    }
}
