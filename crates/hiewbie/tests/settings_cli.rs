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
    let ini = b"[HiewIni 5.03]\r\nStartMode=Code\r\nDefaultCodeSize=16\r\nKbdFlush=On\r\nJumpTable=\"ZQS\"\r\nBar=Percent\r\nWrap=On\r\nTab=Off\r\nLineFeed=LF\r\nHemPath=\"C:\\reference\\Hem\"\r\nColorMain=private-value\r\nFutureSetting=private-future\r\n";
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
    assert_eq!(imported["raw_code_detection"], false);
    assert_eq!(imported["kbd_flush"], true);
    assert_eq!(imported["naked_operands"], false);
    assert_eq!(imported["layout"]["bar"], "percent");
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
            "--bar=right",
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
        override_json["profiles"]["imported"]["layout"]["bar"],
        "right"
    );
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

fn migrated(root: &Path, args: &[&str]) -> (serde_json::Value, String) {
    let output = invoke(root, args);
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{diagnostics}");
    assert!(!diagnostics.contains("private-"));
    let destination = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--write-config="))
        .unwrap();
    let bytes = std::fs::read(root.join(destination)).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("private-"));
    let settings: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let profile = settings["active"].as_str().unwrap();
    (settings["profiles"][profile].clone(), diagnostics)
}

#[test]
fn forest_is_opt_in_and_round_trips_as_a_theme_or_profile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (classic, _) = migrated(root, &["--write-config=default.json"]);
    assert_eq!(classic["theme"], "classic");
    let mut forest = classic;
    forest["theme"] = "forest".into();
    assert_eq!(
        migrated(root, &["--theme=forest", "--write-config=override.json"]).0,
        forest
    );
    assert_eq!(
        migrated(root, &["--profile=forest", "--write-config=forest.json"]).0,
        forest
    );
    for config in ["--config=override.json", "--config=forest.json"] {
        assert_eq!(
            migrated(root, &[config, "--write-config=restored.json"]).0,
            forest
        );
    }
}

#[test]
fn the_alert_sound_is_off_until_the_profile_or_the_launch_turns_it_on() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = "--write-config=out.json";
    let sound = |arguments: &[&str]| migrated(root, arguments).0["alert_sound"].clone();
    assert_eq!(sound(&["--profile=classic", write]), false);
    assert_eq!(sound(&["--profile=hiew-8.63", write]), false);
    // `Beep` of a HIEW INI file was never applied, so it stays a notice.
    std::fs::write(root.join("beep.ini"), b"[HiewIni 5.03]\nBeep=On\n").unwrap();
    let (imported, notices) = migrated(root, &["/INI=beep.ini", write]);
    assert_eq!(imported["alert_sound"], false);
    assert!(
        notices
            .lines()
            .any(|line| line.contains("not applied") && line.contains("Beep")),
        "{notices}"
    );
    assert_eq!(
        sound(&["/INI=beep.ini", "--alert-sound", "on", write]),
        true
    );
    assert_eq!(sound(&["--config=out.json", write]), true);
    assert_eq!(
        sound(&["--config=out.json", "--alert-sound=off", write]),
        false
    );
}

#[test]
fn mixed_ini_keys_need_an_explicit_mode_and_preserve_profile_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ini = b"[HiewIni 5.03]\nTab=Off\nTaBsIzE=4\nCoLoRCodeComment=0x2e\nSaveEditUndo=oN\nHexLineWidth=24\nFutureOption=private-other\n";
    std::fs::write(root.join("mixed.ini"), ini).unwrap();
    let write = "--write-config=out.json";
    let import = "/INI=mixed.ini";
    let later = "--ini-mode=later";
    let (baseline, notices) = migrated(root, &[import, write]);
    assert_eq!(baseline["text"]["tabs"], false);
    assert!(baseline["text"]["tab_size"].is_null());
    assert!(baseline["code_colors"]["comment"].is_null());
    assert!(baseline["layout"]["hex_line_width"].is_null());
    assert_eq!(baseline["save_edit_undo"], false);
    for name in [
        "tabSize",
        "ColorCodeComment",
        "SaveEditUndo",
        "HexLineWidth",
    ] {
        assert!(
            notices
                .lines()
                .any(|line| line.contains("inactive") && line.contains(name)),
            "{notices}"
        );
    }
    assert!(
        notices
            .lines()
            .any(|line| line.contains("Unknown") && line.contains("FutureOption"))
    );
    let explicit = migrated(root, &[import, "--ini-mode", "8.63", write]);
    assert_eq!(explicit.0, baseline);
    let (opt_in, notices) = migrated(root, &[import, later, write]);
    assert_eq!(opt_in["text"]["tabs"], false);
    assert_eq!(opt_in["text"]["tab_size"], 4);
    assert_eq!(opt_in["code_colors"]["comment"], 0x2e);
    assert_eq!(opt_in["layout"]["hex_line_width"], 24);
    // The INI file has no key for the later keyboard.
    assert!(opt_in["later_keys"].is_null());
    assert_eq!(opt_in["save_edit_undo"], true);
    for name in [
        "tabSize",
        "ColorCodeComment",
        "SaveEditUndo",
        "HexLineWidth",
    ] {
        assert!(
            notices
                .lines()
                .any(|line| line.contains("applied") && line.contains(name)),
            "{notices}"
        );
    }
    let reloaded = migrated(root, &["--config=out.json", write]);
    assert_eq!(reloaded.0, opt_in);
    assert!(reloaded.1.is_empty());
    let (explicit, notices) = migrated(root, &[import, later, "--profile=hiew-8.63", write]);
    assert!(explicit["text"]["tab_size"].is_null());
    assert!(explicit["code_colors"]["comment"].is_null());
    assert!(explicit["layout"]["hex_line_width"].is_null());
    assert_eq!(explicit["save_edit_undo"], false);
    assert_ne!(explicit["text"]["tabs"], false);
    assert!(
        !notices
            .lines()
            .any(|line| line.contains("applied") && line.contains("tabSize"))
    );
    let (cli, notices) = migrated(
        root,
        &[
            import,
            later,
            "--tab-size",
            "6",
            "--code-comment-color=31",
            "--hex-line-width=12",
            "--later-keys=on",
            "--save-edit-undo=off",
            write,
        ],
    );
    assert_eq!(cli["text"]["tabs"], false);
    assert_eq!(cli["text"]["tab_size"], 6);
    assert_eq!(cli["code_colors"]["comment"], 31);
    assert_eq!(cli["layout"]["hex_line_width"], 12);
    assert_eq!(cli["later_keys"], true);
    assert_eq!(cli["save_edit_undo"], false);
    assert!(
        !notices
            .lines()
            .any(|line| line.contains("applied") && line.contains("ColorCodeComment"))
    );
    assert_eq!(std::fs::read(root.join("mixed.ini")).unwrap(), ini);
}

#[test]
fn later_keys_reject_invalid_or_duplicate_active_values_without_disclosing_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for invalid in [
        "tabSize=0",
        "TABSIZE=33",
        "tabSize=private-size",
        "tabSize=3\ntabsize=5",
        "ColorCodeComment=256",
        "ColorCodeComment=private-color",
        "ColorCodeComment=0x2E\ncolorcodecomment=31",
        "HexLineWidth=0",
        "HEXLINEWIDTH=65",
        "HexLineWidth=private-line",
        "HexLineWidth=16\nhexlinewidth=16",
        "SaveEditUndo=private-undo",
        "SaveEditUndo=On\nsaveeditundo=On",
    ] {
        let ini = format!("[HiewIni 5.03]\nTab=On\n{invalid}\n");
        std::fs::write(root.join("mixed.ini"), &ini).unwrap();
        let write = "--write-config=out.json";
        let import = "--ini=mixed.ini";
        let ordinary = migrated(root, &[import, write]);
        assert_eq!(ordinary.0["text"]["tabs"], true);
        let before = std::fs::read(root.join("out.json")).unwrap();
        let active = invoke(root, &[import, "--ini-mode=later", write]);
        let error = String::from_utf8(active.stderr).unwrap();
        assert!(!active.status.success(), "{invalid}");
        assert!(!error.contains("private-"), "{error}");
        assert!(
            [
                "tabSize",
                "ColorCodeComment",
                "HexLineWidth",
                "SaveEditUndo"
            ]
            .iter()
            .any(|name| error.contains(name)),
            "{error}"
        );
        assert_eq!(std::fs::read(root.join("out.json")).unwrap(), before);
        assert_eq!(
            std::fs::read_to_string(root.join("mixed.ini")).unwrap(),
            ini
        );
    }
    for invalid in [
        &["--tab-size=0"][..],
        &["--tab-size=33"],
        &["--tab-size=-1"],
        &["--code-comment-color=256"],
        &["--ini-mode=auto"],
        &["--ini-mode=later", "--ini-mode=8.63"],
        &["--tab-size=3", "--tab-size=5"],
        &["--hex-line-width=0"],
        &["--hex-line-width=65"],
        &["--hex-line-width=wide"],
        &["--save-edit-undo=1"],
        &["--alert-sound=yes"],
        &["--alert-sound=on", "--alert-sound=off"],
        &["--save-edit-undo=on", "--save-edit-undo=on"],
        &["--hex-line-width=16", "--hex-line-width=24"],
        &["--later-keys=yes"],
        &["--later-keys", "on", "--later-keys=on"],
    ] {
        let mut args = invalid.to_vec();
        args.push("--write-config=bad.json");
        assert!(!invoke(root, &args).status.success());
        assert!(!root.join("bad.json").exists());
    }
}

#[test]
fn later_ini_values_cannot_override_a_named_profile_or_command_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ini = b"[HiewIni 5.03]\nTab=On\ntabSize=private-size\nColorCodeComment=0x1d\n";
    std::fs::write(root.join("hiew8.ini"), ini).unwrap();
    let later = "--ini-mode=later";
    let write = "--write-config=out.json";
    let (active, notices) = migrated(root, &[later, "--tab-size=3", write]);
    assert_eq!(active["text"]["tab_size"], 3);
    assert_eq!(active["text"]["tabs"], true);
    assert_eq!(active["code_colors"]["comment"], 0x1d);
    assert!(
        notices
            .lines()
            .any(|line| line.contains("inactive") && line.contains("tabSize"))
    );
    assert!(
        notices
            .lines()
            .any(|line| line.contains("applied") && line.contains("ColorCodeComment"))
    );
    let (classic, _) = migrated(
        root,
        &[later, "--profile=classic", "--write-config=native.json"],
    );
    assert!(classic["text"]["tab_size"].is_null());
    let (changed, notices) = migrated(
        root,
        &[
            "--config=out.json",
            "--profile=imported",
            "--tab-size=8",
            "--code-comment-color=0X3f",
            "--write-config=changed.json",
        ],
    );
    assert!(notices.is_empty());
    assert!(changed["text"].get("tab_size").is_none());
    assert_eq!(changed["code_colors"]["comment"], 0x3f);
    assert_eq!(migrated(root, &["--config=out.json", write]).0, active);
    assert_eq!(std::fs::read(root.join("hiew8.ini")).unwrap(), ini);
    assert!(
        !invoke(root, &["--config=out.json", later, write])
            .status
            .success()
    );
}

#[test]
fn malformed_native_tab_sizes_and_attributes_do_not_replace_a_valid_config() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = "--write-config=out.json";
    migrated(root, &["--tab-size=32", "--code-comment-color=0xff", write]);
    let original = std::fs::read(root.join("out.json")).unwrap();
    for invalid in [
        serde_json::json!({"text":{"tab_size":0}}),
        serde_json::json!({"text":{"tab_size":33}}),
        serde_json::json!({"text":{"tab_size":1.5}}),
        serde_json::json!({"layout":{"hex_line_width":0}}),
        serde_json::json!({"layout":{"hex_line_width":65}}),
        serde_json::json!({"layout":{"hex_line_width":"16"}}),
        serde_json::json!({"later_keys":1}),
        serde_json::json!({"save_edit_undo":"on"}),
        serde_json::json!({"alert_sound":"on"}),
        serde_json::json!({"code_colors":{"comment":-1}}),
        serde_json::json!({"code_colors":{"comment":256}}),
    ] {
        let config =
            serde_json::json!({"version":1,"active":"custom","profiles":{"custom":invalid}});
        std::fs::write(root.join("bad.json"), config.to_string()).unwrap();
        let result = invoke(root, &["--config=bad.json", write]);
        assert!(!result.status.success(), "{config}");
        assert_eq!(std::fs::read(root.join("out.json")).unwrap(), original);
    }
}
