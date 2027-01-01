//! `hiewbie --identify` without a terminal.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[path = "../../../tests/fixtures/descriptor_images.rs"]
#[allow(dead_code)]
mod descriptor;
#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos;
#[path = "../../../tests/fixtures/identity_images.rs"]
mod identity;
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear;
#[path = "../../../tests/fixtures/macho_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod macho;
#[path = "../../../tests/fixtures/ne_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod ne;
#[path = "../../../tests/fixtures/netware_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod netware;
#[path = "../../../tests/fixtures/te_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod te;

const X86_64: u32 = 0x0100_0007;
const ARM64: u32 = 0x0100_000c;

fn identify(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .arg("--identify")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}

fn folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let mut packed = dos::mz();
    packed[0x1c..0x20].copy_from_slice(b"LZ91");
    fs::write(folder.path().join("game.exe"), packed).unwrap();
    fs::write(folder.path().join("read me.txt"), "hello\n").unwrap();
    fs::write(folder.path().join("empty"), "").unwrap();
    fs::create_dir(folder.path().join("docs")).unwrap();
    folder
}

/// Images of every kind, with everything that a build can leave in them.
fn executables() -> Vec<(&'static str, Vec<u8>)> {
    let notes = [
        (
            "GNU",
            1,
            &[0, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0][..],
        ),
        ("GNU", 3, &[0xa5; 20]),
    ];
    let elf = identity::Elf {
        interpreter: Some("/lib64/ld-linux-x86-64.so.2"),
        libraries: Some(&["libm.so.6", "libc.so.6"]),
        shared: true,
        pie: true,
        notes: &notes,
        sections: true,
        debug_info: true,
        symbols: true,
        ..identity::Elf::default()
    };
    let mut elf_with_data = elf.image();
    elf_with_data.extend([0x55; 32]);
    let thin = macho::inline_metadata(X86_64, false);
    let mut universal = [0xcafe_babe, 2].map(u32::to_be_bytes).concat();
    for (index, cpu) in [X86_64, ARM64].into_iter().enumerate() {
        let at = 0x1000 * (index as u32 + 1);
        for word in [cpu, 0, at, thin.len() as u32, 12] {
            universal.extend(word.to_be_bytes());
        }
    }
    for (index, cpu) in [X86_64, ARM64].into_iter().enumerate() {
        universal.resize(0x1000 * (index + 1), 0);
        universal.extend(macho::inline_metadata(cpu, false));
    }
    let windows = identity::signed_pe_with_overlay(64);
    let function = descriptor::descriptor(descriptor::CODE + 0x10, false);
    vec![
        ("dos.exe", dos::mz()),
        ("dos-overlay.exe", dos::nested_overlays(false)),
        ("windows16.exe", ne::with_loader()),
        ("vxd.le", linear::with_tables(false)),
        ("os2.lx", linear::with_tables(true)),
        (
            "netware.nlm",
            netware::with_product_version(0, [1, 2, 3, 1998, 4, 5], false),
        ),
        ("dotnet.exe", identity::pe(32)),
        ("windows-cut.exe", windows[..0x130].to_vec()),
        ("windows.exe", windows),
        ("linux", elf.image()),
        ("linux-overlay", elf_with_data),
        ("linux-cut", elf.image()[..0x100].to_vec()),
        ("mac", thin),
        ("mac-universal", universal),
        ("firmware.te", te::te64()),
        ("itanium.exe", descriptor::pe(descriptor::DATA, &function)),
        ("itanium.te", descriptor::te(descriptor::DATA, &function)),
        (
            "powerpc64",
            descriptor::elf(
                (descriptor::EM_PPC64, 1),
                false,
                descriptor::DATA,
                &function,
            ),
        ),
    ]
}

/// The stored answers are in `tests/identify`. After a change that is meant,
/// `HIEWBIE_UPDATE_IDENTIFY=1` writes them again.
#[test]
fn executables_are_described_with_their_facts() {
    let folder = tempfile::tempdir().unwrap();
    let mut names = Vec::new();
    for (name, bytes) in executables() {
        fs::write(folder.path().join(name), bytes).unwrap();
        names.push(name);
    }
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/identify");
    for (option, file) in [(None, "facts.txt"), (Some("--json"), "facts.json")] {
        let arguments: Vec<_> = option.into_iter().chain(names.iter().copied()).collect();
        let output = identify(folder.path(), &arguments);
        assert_eq!(text(&output.stderr), "");
        assert!(output.status.success());
        let printed = text(&output.stdout);
        let path = golden.join(file);
        if std::env::var_os("HIEWBIE_UPDATE_IDENTIFY").is_some() {
            fs::write(&path, &printed).unwrap();
        }
        assert_eq!(printed, text(&fs::read(&path).unwrap()), "{file}");
    }
}

#[test]
fn brief_output_has_one_line_for_every_file() {
    let folder = folder();
    let output = identify(
        folder.path(),
        &["--brief", "game.exe", "read me.txt", "empty", "docs"],
    );
    assert!(output.status.success());
    assert_eq!(text(&output.stderr), "");
    assert_eq!(
        text(&output.stdout),
        "game.exe: MS-DOS executable, MZ for MS-DOS, LZEXE v0.91 compressed\n\
         read me.txt: ASCII text\n\
         empty: empty\n\
         docs: directory\n"
    );
}

#[test]
fn a_missing_file_does_not_stop_the_others() {
    let folder = folder();
    let output = identify(folder.path(), &["missing", "read me.txt"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        "hiewbie: 1 file could not be identified\n"
    );
    let printed = text(&output.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    assert!(lines[0].starts_with("missing: cannot open ("), "{printed}");
    assert_eq!(lines[1..], ["read me.txt: ASCII text"]);
}

#[test]
fn json_has_a_schema_version() {
    let folder = folder();
    let output = identify(
        folder.path(),
        &[
            "--json", "--brief", "game.exe", "docs", "missing", "missing",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        "hiewbie: 2 files could not be identified\n"
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    let files = report["files"].as_array().unwrap();
    assert_eq!(
        files[0],
        serde_json::json!({
            "path": "game.exe",
            "size": dos::mz().len(),
            "type": "MS-DOS executable, MZ for MS-DOS, LZEXE v0.91 compressed",
        })
    );
    assert_eq!(
        files[1],
        serde_json::json!({ "path": "docs", "type": "directory" })
    );
    assert_eq!(files[2]["path"], "missing");
    assert!(files[2]["error"].is_string());
    assert_eq!(files.len(), 4);
}

#[test]
fn files_are_only_read() {
    let folder = folder();
    let path = folder.path().join("game.exe");
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    assert!(identify(folder.path(), &["game.exe"]).status.success());
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    let mut names: Vec<_> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["docs", "empty", "game.exe", "read me.txt"]);
}

#[test]
fn wrong_arguments_are_refused() {
    let folder = folder();
    for (arguments, message) in [
        (&[][..], "--identify requires at least one file"),
        (&["--json"], "--identify requires at least one file"),
        (
            &["empty", "--dump"],
            "--identify accepts only --json, --brief, --subfolders and files, not --dump",
        ),
        (&[""], "--identify requires file names that are not empty"),
    ] {
        let output = identify(folder.path(), arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(text(&output.stderr), format!("hiewbie: {message}\n"));
    }
    // After `--` everything is a file.
    fs::write(folder.path().join("--json"), "x\n").unwrap();
    let output = identify(folder.path(), &["--", "--json"]);
    assert_eq!(text(&output.stdout), "--json: ASCII text\n");
}
