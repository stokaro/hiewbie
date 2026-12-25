//! A member of an archive as the file of a command, without a terminal.

#![cfg(not(target_os = "freebsd"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn archives() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/archives")
}

fn hiewbie(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .current_dir(archives())
        .output()
        .unwrap()
}

fn printed(arguments: &[&str]) -> String {
    let output = hiewbie(arguments);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_member_prints_what_the_unpacked_file_prints() {
    let unpacked = "../hiew_names/pe.bin";
    for archive in ["tools.zip", "tools.7z", "tools.tar.gz"] {
        let member = format!("{archive}/HELLO.EXE");
        for option in ["--headers", "--dump", "--exports", "--disassemble"] {
            assert_eq!(
                printed(&[option, &member]),
                printed(&[option, unpacked]),
                "{option} {member}"
            );
        }
    }
    let nested = printed(&["--dump", "tools.zip/inner.zip/deep/inner.txt"]);
    assert!(nested.contains("A text in an arc"), "{nested}");
    let single = printed(&["--dump", "readme.txt.gz/readme.txt"]);
    assert!(single.contains("A text in a fold"), "{single}");
}

#[test]
fn an_archive_itself_prints_its_bytes() {
    let bytes = printed(&["--dump", "tools.zip"]);
    assert!(bytes.contains("50 4B 03 04"), "{bytes}");
    let identity = printed(&["--identify", "tools.zip/HELLO.EXE"]);
    assert!(identity.contains("PE"), "{identity}");
}

#[test]
fn a_path_that_leads_nowhere_and_a_password_are_errors() {
    for (path, reason) in [
        ("tools.zip/absent.exe", "the archive has no absent.exe"),
        ("tools.zip/docs", "this is a folder"),
        ("locked.zip/HELLO.EXE", "the archive needs a password"),
    ] {
        let output = hiewbie(&["--dump", path]);
        assert!(!output.status.success(), "{path}");
        assert!(output.stdout.is_empty(), "{path}");
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(message.contains(reason), "{path}: {message}");
    }
}
