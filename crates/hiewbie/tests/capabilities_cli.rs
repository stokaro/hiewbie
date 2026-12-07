use std::process::{Command, Output, Stdio};

fn invoke(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .unwrap()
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
    #[cfg(windows)]
    assert!(
        details
            .iter()
            .any(|row| row.as_str().unwrap().contains("DACL"))
    );
    #[cfg(target_os = "freebsd")]
    assert!(
        details
            .iter()
            .any(|row| row.as_str().unwrap().contains("NFSv4"))
    );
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
    assert!(text.contains("iced-x86 1.22.0"));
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
