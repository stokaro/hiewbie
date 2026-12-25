use super::*;

const VALID: &str = r#"{
    "version": 1,
    "active": "reading",
    "profiles": {
        "reading": {
            "theme": "monochrome",
            "startup": "code",
            "raw_decoder": "x86-16",
            "text": {"encoding": "utf-8", "newline": "lf", "wrap": true, "tabs": false},
            "kbd_flush": true,
            "jump_table": "ZQS",
            "aliases": [
                {"context": "hex-view", "key": "Alt+Shift+F2", "command": "navigate.open-goto"},
                {"context": "hex-edit", "key": "Alt+Shift+F2", "command": "edit.undo"}
            ]
        }
    }
}"#;

#[test]
fn profile_round_trip_and_cli_overrides_preserve_other_fields() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("settings.json");
    std::fs::write(&config, VALID).unwrap();
    let (active, document, name) = resolve(
        &Options {
            theme: Some(Theme::HighContrast),
            flush: Some(false),
            ..Default::default()
        },
        Some(config.clone()),
        None,
    );
    assert!(active.warnings.is_empty(), "{:?}", active.warnings);
    assert_eq!(name, "reading");
    assert_eq!(active.profile.theme, Theme::HighContrast);
    assert!(!active.profile.kbd_flush);
    assert_eq!(active.profile.startup, Some(StartupView::Code));
    assert_eq!(active.profile.raw_decoder.mode(), Some(DecodeMode::X86_16));
    assert_eq!(active.profile.text.newline, Newline::Lf);
    assert_eq!(active.jump_table.return_key(), 'Z');
    assert_eq!(active.jump_table.target_keys(), b"QS");
    assert_eq!(active.aliases.len(), 2);
    assert_eq!(active.hem, ResourcePolicy::default());

    let encoded = storage::json(&document, MAX_CONFIG_BYTES).unwrap();
    let restored = Preferences::parse(&encoded).unwrap();
    assert_eq!(restored.select("reading").unwrap().theme, Theme::Monochrome);
    assert!(restored.select("reading").unwrap().kbd_flush);
    assert_eq!(std::fs::read_to_string(config).unwrap(), VALID);

    let (builtin, ..) = resolve(
        &Options {
            profile: Some("hiew-8.63".into()),
            ..Default::default()
        },
        None,
        None,
    );
    assert_eq!(builtin.profile.startup, Some(StartupView::Text));
    assert_eq!(builtin.profile.raw_decoder.mode(), Some(DecodeMode::X86_16));
    assert!(builtin.profile.kbd_flush);
    assert!(builtin.profile.arm_code_detection);
    assert!(!builtin.profile.raw_code_detection);
    assert_eq!(builtin.profile.autoload_names, AutoloadNames::Always);
    let classic = Profile::default();
    assert_eq!(classic.raw_decoder.mode(), None);
    assert!(!classic.arm_code_detection);
    assert!(classic.raw_code_detection);
    assert!(!classic.kbd_flush);
    assert_eq!(classic.autoload_names, AutoloadNames::Ask);
    // HIEW 8.63 reads no linker map when it opens a file.
    assert_eq!(builtin.profile.autoload_map, AutoloadNames::Never);
    assert_eq!(classic.autoload_map, AutoloadNames::Ask);
    // HIEW 8.63 overwrites the bytes after a shorter instruction silently.
    assert!(!builtin.profile.confirm_longer_instruction);
    assert!(classic.confirm_longer_instruction);
}

#[test]
fn wide_rows_default_on_and_follow_the_selected_profile_and_cli() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("settings.json");
    let read = |wide| {
        resolve(
            &Options {
                wide,
                ..Default::default()
            },
            Some(config.clone()),
            None,
        )
        .0
    };
    std::fs::write(&config, VALID).unwrap();
    assert!(read(None).profile.layout.wide);
    for (stored, value) in [("false", false), ("true", true)] {
        let json = VALID.replace(
            "\"kbd_flush\": true",
            &format!("\"layout\": {{\"wide\": {stored}}}"),
        );
        std::fs::write(&config, &json).unwrap();
        let session = read(None);
        assert!(session.warnings.is_empty());
        assert_eq!(session.profile.layout.wide, value);
        assert_eq!(read(Some(!value)).profile.layout.wide, !value);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), json);
        let output = dir.path().join(stored);
        Settings::write(
            &Options {
                config: Some(config.clone()),
                wide: Some(!value),
                ..Default::default()
            },
            &output,
        )
        .unwrap();
        let prefs = Preferences::parse(&std::fs::read(output).unwrap()).unwrap();
        let saved = prefs.select("reading").unwrap();
        assert_eq!(saved.layout.wide, !value);
        assert_eq!(saved.theme, Theme::Monochrome);
    }
    for invalid in [
        r#"{"wide":"yes"}"#,
        r#"{"wide":false,"wide":true}"#,
        r#"{"width":16}"#,
    ] {
        let json = VALID.replace("\"kbd_flush\": true", &format!("\"layout\": {invalid}"));
        std::fs::write(&config, &json).unwrap();
        let session = read(None);
        assert!(session.warnings[0].contains("Invalid configuration"));
        assert!(session.profile.layout.wide);
        assert!(!read(Some(false)).profile.layout.wide);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), json);
    }
}

#[test]
fn autoload_names_and_map_accept_their_three_values_only() {
    let parse = |key: &str, value: &str| {
        let text = format!(
            r#"{{"version": 1, "active": "mine", "profiles": {{"mine": {{"{key}": {value}}}}}}}"#
        );
        Preferences::parse(text.as_bytes())
    };
    for (value, expected) in [
        (r#""ask""#, AutoloadNames::Ask),
        (r#""always""#, AutoloadNames::Always),
        (r#""never""#, AutoloadNames::Never),
    ] {
        let config = parse("autoload_names", value).unwrap();
        let profile = config.select("mine").unwrap();
        assert_eq!(profile.autoload_names, expected);
        assert_eq!(profile.autoload_map, AutoloadNames::Ask);
        let config = parse("autoload_map", value).unwrap();
        let profile = config.select("mine").unwrap();
        assert_eq!(profile.autoload_map, expected);
        assert_eq!(profile.autoload_names, AutoloadNames::Ask);
    }
    for key in ["autoload_names", "autoload_map"] {
        assert!(parse(key, "true").is_err());
        assert!(parse(key, r#""sometimes""#).is_err());
    }
}

#[test]
fn a_profile_chooses_what_an_archive_shows() {
    let parse = |value: &str| {
        let text = format!(
            r#"{{"version": 1, "active": "mine", "profiles": {{"mine": {{"archives": {value}}}}}}}"#
        );
        Preferences::parse(text.as_bytes())
    };
    let archives = |value| {
        let config = parse(value).unwrap();
        config.select("mine").unwrap().archives
    };
    assert_eq!(archives(r#""ask""#), Archives::Ask);
    assert_eq!(archives(r#""list""#), Archives::List);
    assert_eq!(archives(r#""bytes""#), Archives::Bytes);
    for value in ["true", r#""always""#, r#""List""#] {
        assert!(parse(value).is_err(), "{value}");
    }
    assert_eq!(Profile::default().archives, Archives::Ask);
    // HIEW 8.63 reads no archives.
    let (builtin, ..) = resolve(
        &Options {
            profile: Some("hiew-8.63".into()),
            ..Default::default()
        },
        None,
        None,
    );
    assert_eq!(builtin.profile.archives, Archives::Bytes);
}

#[test]
fn explicit_profile_wins_over_ini_values_but_keeps_name_only_notices() {
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("hiew8.ini");
    std::fs::write(
        &ini,
        "[HiewIni 5.03]\nStartMode=Code\nHemPath=private-hem\nColorMain=secret-value\n",
    )
    .unwrap();
    let (settings, _, active) = resolve(
        &Options {
            ini: Some(ini),
            profile: Some("classic".into()),
            ..Default::default()
        },
        None,
        None,
    );
    assert_eq!(active, "classic");
    assert_eq!(settings.profile.startup, None);
    assert_eq!(settings.profile.hem_directory, None);
    assert_eq!(settings.ini_notices.len(), 1);
    assert!(settings.ini_notices[0].contains("ColorMain"));
    assert!(!settings.ini_notices[0].contains("secret-value"));
}

#[test]
fn imported_relative_hem_path_is_resolved_beside_the_ini() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("configuration");
    std::fs::create_dir(&config).unwrap();
    let ini = config.join("hiew8.ini");
    std::fs::write(&ini, "[HiewIni 5.03]\nHemPath=Hem\n").unwrap();
    let (settings, _, active) = resolve(
        &Options {
            ini: Some(ini),
            ..Default::default()
        },
        None,
        None,
    );
    assert_eq!(active, "imported");
    assert_eq!(settings.profile.hem_directory, Some(config.join("Hem")));
}

#[test]
fn spill_limits_round_trip_and_default_independently() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let options = Options {
        config: Some(path.clone()),
        ..Default::default()
    };
    for (fields, bytes, segments) in [
        ("", 1 << 30, 65_536),
        (r#""spill": {},"#, 1 << 30, 65_536),
        (r#""spill": {"bytes": 4194304},"#, 4 << 20, 65_536),
        (r#""spill": {"segments": 32},"#, 1 << 30, 32),
        (
            r#""spill": {"bytes": 2147483648, "segments": 131072},"#,
            2 << 30,
            131_072,
        ),
    ] {
        let input = format!(r#"{{"version":1,"active":"classic",{fields}"profiles":{{}}}}"#);
        std::fs::write(&path, input).unwrap();
        Settings::write(&options, &path).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["spill"]["bytes"], bytes);
        assert_eq!(saved["spill"]["segments"], segments);
        assert_eq!(saved["spill"]["journal"], true);
        let settings = Settings::resolve(&options);
        assert!(settings.pending_journal);
        assert!(settings.warnings.is_empty());
        assert_eq!(settings.spill.bytes, bytes);
        assert_eq!(settings.spill.segments, segments);
        assert_eq!(
            settings.spill.memory_entries,
            hiewbie_core::MAX_PENDING_BYTES
        );
    }
}

#[test]
fn pending_journal_opt_out_survives_write_and_config_errors_disable_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let options = Options {
        config: Some(path.clone()),
        ..Default::default()
    };
    assert!(!Settings::resolve(&options).pending_journal);
    std::fs::write(
        &path,
        r#"{"version":1,"active":"classic","profiles":{},"spill":{"journal":false}}"#,
    )
    .unwrap();
    assert!(!Settings::resolve(&options).pending_journal);
    Settings::write(&options, &path).unwrap();
    let settings = Settings::resolve(&options);
    assert!(!settings.pending_journal);
    assert!(settings.warnings.is_empty());
    std::fs::write(
        &path,
        r#"{"version":1,"active":"classic","profiles":{},"spill":{"journal":"no"}}"#,
    )
    .unwrap();
    let settings = Settings::resolve(&options);
    assert!(!settings.pending_journal);
    assert!(!settings.warnings.is_empty());
}

#[test]
fn invalid_spill_limits_identify_the_field_and_preserve_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let options = Options {
        config: Some(path.clone()),
        ..Default::default()
    };
    for (field, invalid) in [
        ("bytes", "4194303"),
        ("bytes", "2147483649"),
        ("segments", "31"),
        ("segments", "131073"),
        ("bytes", "-1"),
        ("bytes", "null"),
        ("segments", "3.5"),
        ("segments", r#""32""#),
        ("bytes", "18446744073709551616"),
    ] {
        let input = format!(
            r#"{{"version":1,"active":"classic","spill":{{"{field}":{invalid}}},"profiles":{{}}}}"#
        );
        std::fs::write(&path, &input).unwrap();
        let settings = Settings::resolve(&options);
        assert_eq!(settings.spill, hiewbie_core::SpillLimits::default());
        let message = format!("spill.{field}");
        assert!(
            settings.warnings[0].contains(&message),
            "{:?}",
            settings.warnings
        );
        assert!(
            Settings::write(&options, &path)
                .unwrap_err()
                .contains(&message)
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), input);
    }
}

#[test]
fn portable_hem_resources_round_trip_and_validate_artifact_overrides() {
    let identity = "abababababababababababababababababababababababababababababababab";
    let configured = VALID.replace(
        "\"profiles\": {",
        &format!(
            "\"hem\": {{\"portable\": {{\
             \"module_bytes\": 33554432, \
             \"total_module_bytes\": 100663296, \
             \"module_count\": 12, \
             \"memory_bytes\": 134217728, \
             \"address_space_bytes\": 536870912, \
             \"overrides\": {{\"{identity}\": {{\
             \"module_bytes\": 50331648, \
             \"total_module_bytes\": 167772160, \
             \"module_count\": 20, \
             \"memory_bytes\": 268435456, \
             \"address_space_bytes\": 805306368}}}}}}}}, \
             \"profiles\": {{"
        ),
    );
    let preferences = Preferences::parse(configured.as_bytes()).unwrap();
    let policy = preferences.hem.portable.policy().unwrap();
    assert_eq!(policy.module_bytes, 32 << 20);
    assert_eq!(policy.total_module_bytes, 96 << 20);
    assert_eq!(policy.module_count, 12);
    assert_eq!(policy.memory_bytes, 128 << 20);
    assert_eq!(policy.address_space_bytes, 512 << 20);
    assert_eq!(
        policy.effective(&[0xAB; 32], true),
        portable::EffectivePolicy {
            module_bytes: 48 << 20,
            total_module_bytes: 160 << 20,
            module_count: 20,
            memory_bytes: 256 << 20,
            address_space_bytes: 768 << 20,
        }
    );
    let encoded = storage::json(&preferences, MAX_CONFIG_BYTES).unwrap();
    let restored = Preferences::parse(&encoded).unwrap();
    assert_eq!(restored.hem.portable.policy().unwrap(), policy);
}

#[test]
fn invalid_portable_hem_resources_fall_back_visibly() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("settings.json");
    let invalid = VALID.replace(
        "\"profiles\": {",
        "\"hem\": {\"portable\": {\"memory_bytes\": 3000000}}, \"profiles\": {",
    );
    std::fs::write(&config, invalid).unwrap();
    let (settings, _, _) = resolve(&Options::default(), Some(config), None);
    assert_eq!(settings.hem, ResourcePolicy::default());
    assert!(
        settings
            .warnings
            .iter()
            .any(|warning| warning.contains("guest memory is 3000000 bytes")),
        "{:?}",
        settings.warnings
    );
}

#[test]
fn corrupt_unknown_and_invalid_configs_fail_safe() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("settings.json");
    for (input, message) in [
        (
            String::from(r#"{"version":1,"active":"wide","profiles":{"wide":{},"wide":{}}}"#),
            "duplicate profile",
        ),
        (
            VALID.replace("\"version\": 1", "\"version\": 42"),
            "unsupported configuration version 42",
        ),
        (
            VALID.replace("\"wrap\": true", "\"unknown\": 17"),
            "unknown field",
        ),
        (
            VALID.replace("\"wrap\": true", "\"wrap\": \"sometimes\""),
            "invalid type",
        ),
        (
            VALID.replace("\"active\": \"reading\"", "\"active\": \"missing\""),
            "unknown profile",
        ),
        (String::from("invalid JSON"), "Invalid configuration"),
    ] {
        std::fs::write(&config, &input).unwrap();
        let (settings, _, _) = resolve(&Options::default(), Some(config.clone()), None);
        assert!(
            settings.warnings[0].contains(message),
            "{:?}",
            settings.warnings
        );
        assert_eq!(settings.profile.theme, Theme::Classic);
        assert_eq!(settings.jump_table, JumpTable::default());
        assert_eq!(std::fs::read_to_string(&config).unwrap(), input);
    }
    std::fs::File::create(&config)
        .unwrap()
        .set_len(MAX_CONFIG_BYTES as u64 + 1)
        .unwrap();
    let (settings, ..) = resolve(&Options::default(), Some(config), None);
    assert!(settings.warnings[0].contains("byte limit"));
}

#[test]
fn aliases_diagnose_collisions_and_protect_existing_commands() {
    let duplicate = VALID
        .replace("\"hex-edit\"", "\"hex-view\"")
        .replace("edit.undo", "tools.calculator");
    let error = Preferences::parse(duplicate.as_bytes()).unwrap_err();
    assert!(error.contains("HexView") && error.contains("already assigned"));
    let fixed = VALID.replace("Alt+Shift+F2", "F1");
    assert!(
        Preferences::parse(fixed.as_bytes())
            .unwrap_err()
            .contains("reserved key map")
    );
    let wrong_context = VALID.replace("edit.undo", "search.open");
    assert!(
        Preferences::parse(wrong_context.as_bytes())
            .unwrap_err()
            .contains("HexEdit")
    );
}

#[test]
fn path_roles_are_independent_and_config_cannot_be_state() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("settings.json");
    let state = dir.path().join("positions.json");
    std::fs::write(&config, VALID).unwrap();
    let (settings, ..) = resolve(
        &Options {
            state: Some(state.clone()),
            ..Default::default()
        },
        Some(config.clone()),
        None,
    );
    assert_eq!(settings.state_path.as_deref(), Some(state.as_path()));
    let (settings, ..) = resolve(
        &Options {
            state: Some(dir.path().join("./settings.json")),
            ..Default::default()
        },
        Some(config),
        None,
    );
    assert!(settings.state_path.is_none());
    assert!(settings.warnings[0].contains("shares the configuration path"));

    let missing_ini = dir.path().join("missing.ini");
    let (missing, ..) = resolve(
        &Options {
            ini: Some(missing_ini.clone()),
            state: Some(missing_ini),
            ..Default::default()
        },
        None,
        None,
    );
    assert!(missing.state_path.is_none());
    assert!(
        missing
            .warnings
            .iter()
            .any(|message| message.contains("shares the configuration path"))
    );
}

#[test]
fn settings_write_refuses_to_replace_unrelated_files() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("unrelated.json");
    let input = dir.path().join("settings.ini");
    std::fs::write(&input, "[HiewIni 5.03]\nKbdFlush = Off\n").unwrap();
    std::fs::write(&bad, b"unrelated").unwrap();
    let options = Options {
        ini: Some(input.clone()),
        ..Default::default()
    };
    assert!(Settings::write(&options, &bad).is_err());
    assert_eq!(std::fs::read(&bad).unwrap(), b"unrelated");
    assert!(Settings::write(&options, &input).is_err());
}

#[test]
fn every_built_in_profile_can_be_written_and_selected_again() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.json");
    std::fs::write(
        &base,
        r#"{"version": 1, "active": "classic", "profiles": {}}"#,
    )
    .unwrap();
    for name in BUILT_INS {
        let path = dir.path().join(format!("{name}.json"));
        let options = Options {
            profile: Some((*name).into()),
            config: Some(base.clone()),
            ..Default::default()
        };
        Settings::write(&options, &path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let written = Preferences::parse(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written.active, *name);
        let (settings, ..) = resolve(
            &Options {
                config: Some(path),
                ..Default::default()
            },
            None,
            None,
        );
        assert!(
            settings.warnings.is_empty(),
            "{name}: {:?}",
            settings.warnings
        );
        assert_eq!(
            serde_json::to_value(&settings.profile).unwrap(),
            serde_json::to_value(Profile::builtin(name).unwrap()).unwrap(),
            "{name}"
        );
    }
}
