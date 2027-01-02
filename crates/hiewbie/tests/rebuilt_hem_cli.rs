//! `--run-hem` with the example modules, built by the C compiler of the system.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The name has the ending of this system, as a user would build it.
fn build(source: &Path, folder: &Path) -> PathBuf {
    let ending = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let library = folder
        .join(source.file_stem().unwrap())
        .with_extension(ending);
    let status = Command::new("cc")
        .args([
            "-std=c11", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC",
        ])
        .arg("-I")
        .arg(root().join("crates/hiewbie-native-plugin/include"))
        .arg(source)
        .arg("-o")
        .arg(&library)
        .status()
        .expect("the C compiler of the system");
    assert!(status.success());
    library
}

fn example(name: &str, folder: &Path) -> PathBuf {
    build(&root().join("examples/hem-modules").join(name), folder)
}

fn run(module: &Path, arguments: &[&str], file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        // These modules need no helper.
        .env("HIEWBIE_HEM_HOST", "/nonexistent/helper")
        .arg("--run-hem")
        .arg(module)
        .arg("--json")
        .args(arguments)
        .arg(file)
        .output()
        .unwrap()
}

fn report(output: &Output) -> Value {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn a_rebuilt_module_changes_a_copy_and_leaves_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let module = example("xor-mask.c", folder.path());
    let bytes: Vec<u8> = (0..=255).cycle().take(10_000).collect();
    let file = folder.path().join("input.bin");
    std::fs::write(&file, &bytes).unwrap();
    let copy = folder.path().join("copy.bin");
    let arguments = [
        "--extension-block",
        "0x10:0x2000",
        "--hem-answer",
        "hex:A5 5A FF",
        "--extension-copy",
        copy.to_str().unwrap(),
    ];
    let report = report(&run(&module, &arguments, &file));
    assert_eq!(
        report["module"]["name"], "XOR the block with a mask",
        "{report:#}"
    );
    let mut expected = bytes.clone();
    for (index, byte) in expected[0x10..0x2000].iter_mut().enumerate() {
        *byte ^= [0xA5, 0x5A, 0xFF][index % 3];
    }
    assert!(std::fs::read(&copy).unwrap() == expected);
    assert!(std::fs::read(&file).unwrap() == bytes);
}

#[test]
fn a_rebuilt_module_gives_a_text_for_the_clipboard() {
    let folder = tempfile::tempdir().unwrap();
    let module = example("copy-c.c", folder.path());
    let file = folder.path().join("input.bin");
    std::fs::write(&file, b"AB\0\xFF").unwrap();
    for (answer, expected) in [
        ("1", "const unsigned char data[3] = {0x42,0x00,0xFF};\n"),
        ("2", "\"\\x42\\x00\\xFF\""),
    ] {
        let arguments = ["--extension-block", "1:4", "--hem-answer", answer];
        let report = report(&run(&module, &arguments, &file));
        assert_eq!(report["clipboard"], expected, "{report:#}");
    }
}

#[test]
fn a_module_that_ends_its_process_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("crash.c");
    std::fs::write(
        &source,
        std::fs::read_to_string(root().join("examples/hem-modules/xor-mask.c"))
            .unwrap()
            .replace("    HiewGate_MessageWaitClose();\n", "    abort();\n"),
    )
    .unwrap();
    let module = build(&source, folder.path());
    let file = folder.path().join("input.bin");
    std::fs::write(&file, [7; 64]).unwrap();
    let arguments = ["--extension-block", "0:16", "--hem-answer", "hex:FF"];
    let output = run(&module, &arguments, &file);
    let said = [&output.stdout[..], &output.stderr[..]].concat();
    let said = String::from_utf8_lossy(&said);
    assert!(said.contains("signal") || said.contains("ended"), "{said}");
    assert!(!said.contains("\"changes\": [\n    {"), "{said}");
    assert_eq!(std::fs::read(&file).unwrap(), [7; 64]);
}
