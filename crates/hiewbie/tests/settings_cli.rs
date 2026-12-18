use std::path::Path;
use std::process::{Command, Output, Stdio};

fn invoke(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .current_dir(directory)
        .env("XDG_CONFIG_HOME", directory)
        .env("XDG_STATE_HOME", directory)
        .env("APPDATA", directory)
        .env("LOCALAPPDATA", directory)
        .stdin(Stdio::null())
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn cli_migrates_ini_to_a_versioned_profile_and_reloads_overrides() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let ini = b"[HiewIni 5.03]\r\nStartMode=Code\r\nDefaultCodeSize=16\r\nKbdFlush=On\r\nJumpTable=\"ZQS\"\r\nWrap=On\r\nTab=Off\r\nLineFeed=LF\r\nHemPath=\"C:\\reference\\Hem\"\r\nColorMain=private-value\r\nFutureSetting=private-future\r\n";
    std::fs::write(root.join("source.ini"), ini).unwrap();
    let first = invoke(
        root,
        &[
            "/INI=source.ini",
            "/SAV=session.json",
            "--write-config",
            "settings.json",
        ],
    );
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let diagnostics = String::from_utf8_lossy(&first.stderr);
    assert!(diagnostics.contains("ColorMain"));
    assert!(diagnostics.contains("FutureSetting"));
    assert!(!diagnostics.contains("private-value"));
    assert!(!diagnostics.contains("private-future"));
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("settings.json")).unwrap()).unwrap();
    let imported = &json["profiles"]["imported"];
    assert_eq!(imported["hem_directory"], "C:\\reference\\Hem");
    assert_eq!(json["version"], 1);
    assert_eq!(json["active"], "imported");
    assert_eq!(imported["startup"], "code");
    assert_eq!(imported["raw_decoder"], "x86-16");
    assert_eq!(imported["kbd_flush"], true);
    assert_eq!(imported["naked_operands"], false);
    assert_eq!(imported["text"]["newline"], "lf");
    assert_eq!(imported["text"]["wrap"], true);
    assert_eq!(imported["text"]["tabs"], false);
    assert_eq!(imported["jump_table"], "ZQS");
    assert_eq!(std::fs::read(root.join("source.ini")).unwrap(), ini);
    assert!(!root.join("session.json").exists());

    let next = invoke(
        root,
        &[
            "--config=settings.json",
            "--theme=monochrome",
            "--kbd-flush=off",
            "--naked-operands",
            "on",
            "--write-config=override.json",
        ],
    );
    assert!(
        next.status.success(),
        "{}",
        String::from_utf8_lossy(&next.stderr)
    );
    let override_json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("override.json")).unwrap()).unwrap();
    assert_eq!(override_json["profiles"]["imported"]["theme"], "monochrome");
    assert_eq!(override_json["profiles"]["imported"]["kbd_flush"], false);
    assert_eq!(
        override_json["profiles"]["imported"]["naked_operands"],
        true
    );
    assert_eq!(
        override_json["profiles"]["imported"]["raw_decoder"],
        "x86-16"
    );
}

#[test]
fn cli_refuses_configuration_state_collisions_and_corrupt_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let ini = b"[HiewIni 5.03]\n";
    std::fs::write(root.join("one.ini"), ini).unwrap();
    let collision = invoke(
        root,
        &[
            "/INI=one.ini",
            "/SAV=./one.ini",
            "--write-config=output.json",
        ],
    );
    assert!(!collision.status.success());
    assert!(String::from_utf8_lossy(&collision.stderr).contains("shares the configuration path"));
    assert_eq!(std::fs::read(root.join("one.ini")).unwrap(), ini);
    assert!(!root.join("output.json").exists());
    std::fs::write(root.join("corrupt.json"), b"broken").unwrap();
    let bad = invoke(
        root,
        &["--config=corrupt.json", "--write-config=corrupt.json"],
    );
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Invalid configuration"));
    assert_eq!(std::fs::read(root.join("corrupt.json")).unwrap(), b"broken");
}

#[test]
fn write_config_preserves_portable_hem_resource_policy() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let settings = serde_json::json!({
        "version": 1,
        "active": "classic",
        "profiles": {},
        "hem": {
            "portable": {
                "module_bytes": 33_554_432,
                "total_module_bytes": 100_663_296,
                "module_count": 12,
                "memory_bytes": 134_217_728,
                "overrides": {
                    "abababababababababababababababababababababababababababababababab": {
                        "module_bytes": 50_331_648,
                        "total_module_bytes": 167_772_160,
                        "module_count": 20,
                        "memory_bytes": 268_435_456
                    }
                }
            }
        }
    });
    std::fs::write(
        root.join("settings.json"),
        serde_json::to_vec_pretty(&settings).unwrap(),
    )
    .unwrap();

    let result = invoke(
        root,
        &["--config=settings.json", "--write-config=copy.json"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let copy: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("copy.json")).unwrap()).unwrap();
    assert_eq!(copy["hem"], settings["hem"]);
}
