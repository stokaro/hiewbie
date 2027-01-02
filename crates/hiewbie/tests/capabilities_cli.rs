use std::process::{Command, Output, Stdio};

fn invoke(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// The `extensions.hem` entry when the helper that F11 would start is `helper`.
fn hem_entry(helper: &std::path::Path) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(["--capabilities", "--json"])
        .env("HIEWBIE_HEM_HOST", helper)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    report["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "extensions.hem")
        .unwrap()
        .clone()
}

#[test]
fn the_hem_entry_follows_the_helper_that_this_installation_would_start() {
    let directory = tempfile::tempdir().unwrap();
    let present = directory.path().join("hem-helper");
    std::fs::write(&present, b"MZ").unwrap();
    let missing = directory.path().join("missing.exe");
    let (with, without) = (hem_entry(&present), hem_entry(&missing));
    assert_eq!(with["status"], "limited", "{with}");
    if cfg!(windows) {
        assert_eq!(with["backend"]["name"], "hiewbie-hem-host");
        let limits = with["limitations"].to_string();
        // Compiled support, authorization and coverage are told apart.
        for part in [
            "--run-hem",
            "grant for its SHA-256",
            "outside any sandbox",
            "Windows x64 and ARM64",
            "XorBlock 1.00",
            "PeEntryPointHere 1.05",
            "interactive desktop",
        ] {
            assert!(limits.contains(part), "{part}: {limits}");
        }
    } else {
        assert_eq!(with["backend"]["name"], "hiewbie-hem-portable-host");
        let limits = with["limitations"].to_string();
        for part in [
            "--run-hem",
            "same generic restricted policy",
            "best effort",
            "failure boundary",
            "PeEntryPointHere",
            "Thirty-seven exact SHA-256-bound artifacts",
            "FileWalker 1.12, mbytes2csrc 1.00, CheckSumAdjust 1.33, LibView 1.01, ElTorito 1.00",
            "Thirty-four included public-corpus variants",
            "SVD Hashes 1.02",
            "SVD CopyAs 1.00",
            "does not block the user's run",
        ] {
            assert!(limits.contains(part), "{part}: {limits}");
        }
        assert!(
            !limits.contains("identity-bound service profile"),
            "{limits}"
        );
    }
    assert_eq!(without["status"], "unavailable", "{without}");
    assert_eq!(without["backend"], serde_json::Value::Null);
    if cfg!(windows) {
        let limits = without["limitations"].to_string();
        assert!(limits.contains("Windows x64 and ARM64"), "{limits}");
        assert!(!limits.contains("Only the Windows x64 archive"), "{limits}");
    }
    assert!(
        without["limitations"][0]
            .as_str()
            .unwrap()
            .contains("is not next to")
    );
}

#[test]
fn capability_json_preserves_core_entries_and_lists_native_adapters() {
    let output = invoke(&["--capabilities", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert!(!output.stdout.contains(&0x1B));
    let mut actual: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = actual["capabilities"].as_array_mut().unwrap();
    let position = rows
        .iter()
        .position(|entry| entry["id"] == "raw.native-save")
        .unwrap();
    let save = rows.remove(position);
    assert_eq!(save["status"], "limited");
    assert_eq!(save["category"], "raw");
    let details = save["limitations"].as_array().unwrap();
    assert!(
        details
            .iter()
            .any(|row| row.as_str().unwrap().contains("F10"))
    );
    for warning in [
        "hard links",
        "path absent",
        "Save Copy As",
        ".hiewbie-reserve-",
        "--restore-original puts the original bytes back",
    ] {
        assert!(
            details
                .iter()
                .any(|row| row.as_str().unwrap().contains(warning)),
            "{warning}"
        );
    }
    #[cfg(windows)]
    let metadata = [
        "DACL",
        "SeSecurityPrivilege",
        "per-file audit entries",
        "SACL protection",
    ];
    #[cfg(target_os = "freebsd")]
    let metadata = ["NFSv4", "system xattrs", "hidden attributes"];
    #[cfg(any(windows, target_os = "freebsd"))]
    for warning in metadata {
        assert!(
            details
                .iter()
                .filter_map(|row| row.as_str())
                .any(|row| row.contains(warning)
                    && row.contains("Alt+S (Save Copy As)")
                    && row.contains("leaves the source intact")),
            "{warning}"
        );
    }
    let position = rows
        .iter()
        .position(|entry| entry["id"] == "extensions.hem-source")
        .unwrap();
    let rebuilt = rows.remove(position);
    assert_eq!(rebuilt["category"], "extensions");
    assert_eq!(rebuilt["status"], "limited");
    assert_eq!(rebuilt["backend"]["name"], "hiewbie");
    let position = rows
        .iter()
        .position(|entry| entry["id"] == "session.mcp")
        .unwrap();
    assert_eq!(rows.remove(position)["status"], "limited");
    let position = rows
        .iter()
        .position(|entry| entry["id"] == "format.archive")
        .unwrap();
    let archives = rows.remove(position);
    assert_eq!(archives["category"], "format");
    assert_eq!(archives["status"], "limited");
    assert_eq!(archives["backend"]["name"], "arcforge-core");
    let lock = include_str!("../../../Cargo.lock");
    let reader = format!(
        "name = \"arcforge-core\"\nversion = {}\n",
        archives["backend"]["version"]
    );
    assert!(lock.replace("\r\n", "\n").contains(&reader), "{reader}");
    let position = rows
        .iter()
        .position(|entry| entry["id"] == "raw.native-annotations")
        .unwrap();
    let annotations = rows.remove(position);
    assert_eq!(annotations["status"], "available");
    assert_eq!(annotations["category"], "raw");
    assert_eq!(annotations["backend"]["name"], "hiewbie");
    assert_eq!(
        annotations["modes"],
        serde_json::json!(["text", "hex", "code"])
    );
    assert!(
        annotations["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row.as_str().unwrap().contains("SHA-256"))
    );
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        let raw_device = rows
            .iter_mut()
            .find(|entry| entry["id"] == "devices.raw")
            .unwrap();
        assert_eq!(raw_device["status"], "limited");
        assert_eq!(raw_device["category"], "devices");
        #[cfg(target_os = "linux")]
        assert_eq!(raw_device["backend"]["name"], "Linux block devices");
        #[cfg(target_os = "macos")]
        assert_eq!(raw_device["backend"]["name"], "macOS BSD disk devices");
        #[cfg(windows)]
        assert_eq!(
            raw_device["backend"]["name"],
            "Windows disk and volume handles"
        );
        *raw_device = serde_json::to_value(
            hiewbie_core::capabilities::current()
                .get("devices.raw")
                .unwrap(),
        )
        .unwrap();
    }
    {
        // The native entry depends on the platform helper; see the test above.
        let hem = rows
            .iter_mut()
            .find(|entry| entry["id"] == "extensions.hem")
            .unwrap();
        assert_eq!(hem["category"], "extensions");
        *hem = serde_json::to_value(
            hiewbie_core::capabilities::current()
                .get("extensions.hem")
                .unwrap(),
        )
        .unwrap();
    }
    assert_eq!(
        actual,
        serde_json::to_value(hiewbie_core::capabilities::current()).unwrap()
    );
    assert_eq!(actual["schema_version"], 1);
    let rows = actual["capabilities"].as_array().unwrap();
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/capabilities.json")).unwrap();
    for case in cases["known"].as_array().unwrap() {
        let entry = rows.iter().find(|entry| entry["id"] == case["id"]).unwrap();
        assert_eq!(entry["status"], case["status"], "{}", case["id"]);
        assert_eq!(entry["category"], case["category"], "{}", case["id"]);
        for key in ["modes", "byte_orders"] {
            if let Some(expected) = case.get(key) {
                assert_eq!(&entry[key], expected, "{} {key}", case["id"]);
            }
        }
    }
    for absent in cases["absent"].as_array().unwrap() {
        assert!(!rows.iter().any(|entry| entry["id"] == *absent));
    }
    for module_type in ["nlm", "lan", "dsk"] {
        let id = format!("format.netware.{module_type}");
        let entry = rows.iter().find(|entry| entry["id"] == id).unwrap();
        assert_eq!(entry["status"], "limited");
        assert_eq!(
            entry["modes"],
            serde_json::json!([format!("{module_type}-v4")])
        );
        let coverage = entry["limitations"].as_array().unwrap()[0]
            .as_str()
            .unwrap();
        assert!(coverage.contains("autoload") && coverage.contains("local fixup sites"));
    }
}

#[test]
fn text_report_distinguishes_research_and_independent_operations() {
    let output = invoke(&["--capabilities"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("target runtime evidence is separate"));
    assert!(text.contains("iced-x86 1.23.0"));
    for id in [
        "decode.x86-64",
        "assemble.x86-64",
        "symbols.pe",
        "format.pe",
        "references.x86",
        "raw.native-save",
        "raw.native-annotations",
        "extensions.portable",
        "devices.raw",
    ] {
        assert!(text.contains(id), "{id}");
    }
    assert!(
        text.lines()
            .find(|line| line.starts_with("assemble.aarch64 "))
            .unwrap()
            .contains("limited")
    );
    assert!(!text.contains('\x1B'));
}

#[test]
fn report_rejects_files_conflicting_options_and_unscoped_json() {
    for args in [
        &["--json"][..],
        &["--capabilities", "missing.bin"],
        &["--capabilities", "--dump"],
        &["--capabilities", "--arch=auto"],
        &["--capabilities", "--raw"],
        &["--capabilities", "--read-only"],
        &["--capabilities", "--capabilities"],
        &["--capabilities", "--json", "--json"],
    ] {
        let output = invoke(args);
        assert!(!output.status.success(), "accepted {args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.contains(&0x1B));
    }
    let output = invoke(&["--json", "--capabilities"]);
    assert!(output.status.success());
    assert!(serde_json::from_slice::<serde_json::Value>(&output.stdout).is_ok());
}
