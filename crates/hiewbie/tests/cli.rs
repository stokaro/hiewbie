use std::{
    fs,
    process::{Command, Output, Stdio},
};

#[path = "../../../tests/fixtures/descriptor_images.rs"]
#[allow(dead_code)]
mod descriptor_images;

fn invoke(arguments: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn dump_round_trip_uses_unicode_path_and_requested_offset() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("тест-試験.bin");
    fs::write(&path, b"\x00\x1BHello\xFF").unwrap();
    let result = invoke(&[
        "--dump".as_ref(),
        "--offset".as_ref(),
        "2t".as_ref(),
        path.as_os_str(),
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "0000000000000002  48 65 6C 6C 6F FF                                 |Hello.|\n"
    );
}

#[test]
fn interactive_mode_refuses_nonterminal_streams_without_escape_sequences() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file.bin");
    fs::write(&path, b"original").unwrap();
    let result = invoke(&[path.as_os_str()]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("use --dump"));
    assert!(!result.stdout.contains(&0x1B));
    assert!(!result.stderr.contains(&0x1B));
    assert_eq!(fs::read(path).unwrap(), b"original");
}

#[test]
fn key_report_requires_an_interactive_terminal_and_accepts_no_files() {
    let result = invoke(&["--key-report".as_ref()]);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(!result.stderr.contains(&0x1B));
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("--key-report requires terminal input and output")
    );

    for args in [
        ["--key-report", "input.bin"],
        ["--capabilities", "--key-report"],
    ] {
        let args = args.map(std::ffi::OsStr::new);
        let result = invoke(&args);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("--key-report must be used by itself")
        );
    }
}

#[test]
fn invalid_offset_and_missing_file_return_failure() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file.bin");
    fs::write(&path, b"original").unwrap();
    let result = invoke(&[
        "--dump".as_ref(),
        "--offset=FFFFFFFFFFFFFFFF".as_ref(),
        path.as_os_str(),
    ]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid --offset"));
    let missing = directory.path().join("missing");
    let result = invoke(&["--dump".as_ref(), missing.as_os_str()]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("cannot open"));
}

#[test]
fn startup_end_and_invalid_entry_have_deterministic_output() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("start.bin");
    fs::write(&path, b"AB").unwrap();
    let result = invoke(&["--dump".as_ref(), "--end".as_ref(), path.as_os_str()]);
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.starts_with("0000000000000001  42 "), "{stdout:?}");
    assert!(stdout.ends_with("|B|\n"), "{stdout:?}");

    let result = invoke(&["/Oc=OEP".as_ref(), path.as_os_str()]);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid --entry"));
    let result = invoke(&["/Oh=0".as_ref(), "/Oh=ZZ".as_ref(), path.as_os_str()]);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid --offset"));
    assert_eq!(fs::read(&path).unwrap(), b"AB");

    fs::write(&path, b"").unwrap();
    let result = invoke(&["--dump".as_ref(), "--end".as_ref(), path.as_os_str()]);
    assert!(result.status.success());
    assert_eq!(result.stdout, b"<empty file>\n");
}

#[test]
fn listings_start_at_the_code_behind_a_function_descriptor() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("descriptor.exe");
    let run = |code, output: &str| {
        let data = descriptor_images::descriptor(code, false);
        fs::write(&path, descriptor_images::pe(descriptor_images::DATA, &data)).unwrap();
        let result = invoke(&[
            output.as_ref(),
            "--arch".as_ref(),
            "x86-64".as_ref(),
            "--entry".as_ref(),
            path.as_os_str(),
        ]);
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (
            result.status.success(),
            text(result.stdout),
            text(result.stderr),
        )
    };
    let code = descriptor_images::CODE + 0x10;
    let (listed, rows, _) = run(code, "--disassemble");
    assert!(listed && rows.contains("401010"), "{rows}");
    assert!(!rows.contains("402000"), "{rows}");
    let (listed, headers, _) = run(code, "--headers");
    let lines = "Entry: VA 0000000000402000\nCode entry: VA 0000000000401010\n";
    assert!(listed && headers.contains(lines), "{headers}");

    let reason = "the function descriptor of the entry point names no byte of the file";
    let (listed, rows, error) = run(0, "--disassemble");
    assert!(!listed && rows.is_empty(), "{rows}");
    assert!(
        error.contains(&format!("invalid --entry: {reason}")),
        "{error}"
    );
    let (listed, headers, _) = run(0, "--headers");
    let line = format!("Code entry: unavailable; {reason}\n");
    assert!(listed && headers.contains(&line), "{headers}");
}

#[cfg(unix)]
#[test]
fn dump_handles_native_filename_bytes_and_escapes_error_paths() {
    use std::os::unix::ffi::OsStrExt;
    let directory = tempfile::tempdir().unwrap();
    let path = directory
        .path()
        .join(std::ffi::OsStr::from_bytes(b"file-\xFF\x1B.bin"));
    let created = match fs::write(&path, b"A") {
        Ok(()) => true,
        // APFS rejects a non-UTF-8 filename. That is a filesystem constraint,
        // not an argument-decoding failure; the CLI must report it cleanly.
        Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => false,
        Err(error) => panic!("unexpected fixture creation failure: {error}"),
    };
    let result = invoke(&["--dump".as_ref(), path.as_os_str()]);
    assert_eq!(
        result.status.success(),
        created,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    if created {
        fs::remove_file(&path).unwrap();
    }
    let result = invoke(&["--dump".as_ref(), path.as_os_str()]);
    assert!(!result.status.success());
    assert!(!result.stderr.contains(&0x1B));
    assert!(String::from_utf8_lossy(&result.stderr).contains("\\u{1b}"));
}
