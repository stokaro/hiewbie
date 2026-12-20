use super::*;

fn fixture() -> Manifest {
    serde_json::from_str(include_str!("../../../build/targets.json")).unwrap()
}

#[test]
fn complete_manifest_and_explicit_baselines_are_valid() {
    let manifest = fixture();
    manifest.validate().unwrap();
    assert_eq!(
        manifest
            .targets
            .iter()
            .filter(|target| target.required)
            .count(),
        10
    );
    assert_eq!(manifest.supplemental_artifacts.len(), 1);
    for target in &manifest.targets {
        assert_eq!(target.evidence_status, Pending::Pending);
        assert_eq!(target.build.compiler, manifest.compiler);
        assert_eq!(target.build.msrv, manifest.msrv);
    }
    let windows_arm = manifest.target("aarch64-pc-windows-msvc").unwrap();
    assert_eq!(windows_arm.runtime.minimum_versions["os"], "10.0");
    assert_eq!(windows_arm.runtime.minimum_versions["build"], "26200");
    let browser = manifest.target("wasm32-unknown-unknown").unwrap();
    assert_eq!(browser.runtime.minimum_versions["chrome"], "120.0.6099.109");
}

#[test]
fn missing_duplicate_or_optional_required_targets_fail() {
    let mut missing = fixture();
    missing.targets.remove(0);
    assert!(
        missing
            .validate()
            .unwrap_err()
            .to_string()
            .contains("missing")
    );
    let mut duplicate = fixture();
    duplicate.targets[1].triple = duplicate.targets[0].triple.clone();
    assert!(duplicate.validate().is_err());
    let mut optional = fixture();
    optional.targets[0].required = false;
    assert!(optional.validate().is_err());
    let mut universal = fixture();
    universal.supplemental_artifacts.clear();
    assert!(universal.validate().is_err());
    let mut universal = fixture();
    universal.supplemental_artifacts[0].inputs.pop();
    assert!(universal.validate().is_err());
}

#[test]
fn archive_and_platform_contracts_cannot_silently_change() {
    let mut manifest = fixture();
    manifest.targets[0].build.compiler = "1.90.0".into();
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    let arm_freebsd = manifest
        .targets
        .iter_mut()
        .find(|target| target.triple == "aarch64-unknown-freebsd")
        .unwrap();
    arm_freebsd.build.compiler = "1.98.0".into();
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.targets[0].artifact_template = "hiewbie-{version}-mac.dmg".into();
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.targets[0].runtime.system = System::Linux;
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.targets[0].runtime.machine = "x86_64".into();
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.targets[0].runtime.binary_format = BinaryFormat::Elf;
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.supplemental_artifacts[0].artifact_template = "hiewbie-{version}-universal.pkg".into();
    assert!(manifest.validate().is_err());
}

#[test]
fn capability_and_evidence_claims_require_known_contracts() {
    let mut manifest = fixture();
    manifest
        .capability_profiles
        .get_mut("native")
        .unwrap()
        .required
        .push("decode.imaginary".into());
    assert!(
        manifest
            .validate()
            .unwrap_err()
            .to_string()
            .contains("unknown capability")
    );
    let mut manifest = fixture();
    manifest.targets[0]
        .runtime
        .required_evidence
        .push("always-successful".into());
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.targets[0]
        .runtime
        .runtime_checks
        .retain(|check| check != "save");
    assert!(manifest.validate().is_err());
    let mut value = serde_json::to_value(fixture()).unwrap();
    value["targets"][0]["evidence_status"] = "runtime-verified".into();
    assert!(serde_json::from_value::<Manifest>(value).is_err());
}

#[test]
fn all_targets_require_the_same_host_inspection() {
    let original = fixture();
    for (index, target) in original.targets.iter().enumerate() {
        let mut manifest = original.clone();
        manifest.targets[index]
            .runtime
            .runtime_checks
            .retain(|check| check != HOST_INSPECTION);
        assert!(manifest.validate().is_err(), "{}", target.triple);
    }
}

#[test]
fn freebsd_requires_the_explicit_device_scenarios() {
    let mut manifest = fixture();
    manifest.validate().unwrap();
    let target = manifest
        .targets
        .iter_mut()
        .find(|target| target.triple == "aarch64-unknown-freebsd")
        .unwrap();
    target
        .runtime
        .runtime_checks
        .retain(|check| check != "geom-device-edit-flush-reopen");
    assert!(manifest.validate().is_err());
}

#[test]
fn build_environment_is_reviewed_and_native_host_is_exact() {
    let mut manifest = fixture();
    manifest.targets[0]
        .build
        .environment
        .insert("LD_PRELOAD".into(), "anything".into());
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    manifest.targets[0]
        .build
        .environment
        .insert("MACOSX_DEPLOYMENT_TARGET".into(), "14.0".into());
    assert!(manifest.validate().is_err());
    let mut manifest = fixture();
    if let Ci::Native { host, .. } = &mut manifest.targets[0].ci {
        *host = "different-host".into();
    }
    assert!(manifest.validate().is_err());
}

#[test]
fn version_comparison_uses_numbers_not_lexical_order() {
    assert!(!version_exceeds("2.9", "2.35"));
    assert!(version_exceeds("2.40", "2.35"));
    assert!(!version_exceeds("11.0.0", "11.0"));
    assert!(version_exceeds("private", "2.35"));
}

#[test]
fn helper_rows_distinguish_the_windows_host_and_same_target_interpreter() {
    let manifest = fixture();
    let x64 = manifest.target("x86_64-pc-windows-msvc").unwrap();
    assert_eq!(x64.build.helpers.len(), 1);
    assert_eq!(x64.build.helpers[0].file, "hiewbie-hem-host.exe");
    assert_eq!(x64.build.helpers[0].kind, HelperKind::WindowsX86);
    let windows_helper = x64.build.helpers[0].clone();
    let arm64 = manifest.target("aarch64-pc-windows-msvc").unwrap();
    assert_eq!(arm64.build.helpers, x64.build.helpers);

    let mac = manifest.target("aarch64-apple-darwin").unwrap();
    assert_eq!(mac.build.helpers.len(), 1);
    assert_eq!(mac.build.helpers[0].file, "hiewbie-hem-portable-host");
    assert_eq!(mac.build.helpers[0].kind, HelperKind::PortableNative);
    for triple in [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "riscv64gc-unknown-linux-gnu",
        "x86_64-unknown-freebsd",
        "aarch64-unknown-freebsd",
    ] {
        let target = manifest.target(triple).unwrap();
        assert_eq!(target.build.helpers.len(), 1, "{triple}");
        assert_eq!(target.build.helpers[0].file, "hiewbie-hem-portable-host");
        assert_eq!(target.build.helpers[0].kind, HelperKind::PortableNative);
        assert_eq!(target.build.helpers[0].target, triple);
    }

    let mut missing_helper_check = fixture();
    let linux = missing_helper_check
        .targets
        .iter_mut()
        .find(|target| target.triple == "x86_64-unknown-linux-gnu")
        .unwrap();
    linux
        .runtime
        .runtime_checks
        .retain(|check| check != "portable-hem-helper");
    assert!(missing_helper_check.validate().is_err());

    let mut linux = fixture();
    let index = linux
        .targets
        .iter()
        .position(|target| target.triple == "x86_64-unknown-linux-gnu")
        .unwrap();
    linux.targets[index]
        .build
        .helpers
        .push(windows_helper.clone());
    assert!(linux.validate().unwrap_err().to_string().contains("helper"));

    let mut wrong_portable = fixture();
    wrong_portable.targets[index].build.helpers[0].target = "aarch64-unknown-linux-gnu".into();
    assert!(
        wrong_portable
            .validate()
            .unwrap_err()
            .to_string()
            .contains("helper")
    );

    let index = manifest
        .targets
        .iter()
        .position(|target| target.triple == "x86_64-pc-windows-msvc")
        .unwrap();
    for change in [
        |helper: &mut Helper| helper.target = "x86_64-pc-windows-msvc".into(),
        |helper: &mut Helper| helper.file = "other.exe".into(),
        |helper: &mut Helper| helper.package = "hiewbie".into(),
        |helper: &mut Helper| helper.purpose = " ".into(),
    ] {
        let mut changed = fixture();
        change(&mut changed.targets[index].build.helpers[0]);
        assert!(changed.validate().is_err());
    }
    let mut twice = fixture();
    twice.targets[index].build.helpers.push(windows_helper);
    assert!(twice.validate().is_err());
}

#[test]
fn every_target_selects_its_runtime_class_and_only_emulation_takes_a_replay() {
    let manifest = fixture();
    let class = |triple: &str| manifest.target(triple).unwrap().runtime.minimum_class;
    assert_eq!(class("aarch64-apple-darwin"), RuntimeClass::VirtualMachine);
    assert_eq!(class("x86_64-apple-darwin"), RuntimeClass::VirtualMachine);
    assert_eq!(
        class("x86_64-unknown-linux-gnu"),
        RuntimeClass::VirtualMachine
    );
    assert_eq!(
        class("x86_64-unknown-freebsd"),
        RuntimeClass::VirtualMachine
    );
    assert_eq!(class("aarch64-unknown-linux-gnu"), RuntimeClass::Emulated);
    assert_eq!(class("riscv64gc-unknown-linux-gnu"), RuntimeClass::Emulated);
    assert_eq!(class("aarch64-unknown-freebsd"), RuntimeClass::Emulated);
    assert_eq!(class("wasm32-unknown-unknown"), RuntimeClass::Browser);
    let replays: Vec<_> = manifest
        .targets
        .iter()
        .filter(|target| target.runtime.hardware_replay.is_some())
        .map(|target| target.triple.as_str())
        .collect();
    assert_eq!(replays, ["aarch64-unknown-linux-gnu"]);

    let index = |manifest: &Manifest, triple: &str| {
        manifest
            .targets
            .iter()
            .position(|target| target.triple == triple)
            .unwrap()
    };
    let mut browser = fixture();
    let native = index(&browser, "x86_64-unknown-linux-gnu");
    browser.targets[native].runtime.minimum_class = RuntimeClass::Browser;
    assert!(
        browser
            .validate()
            .unwrap_err()
            .to_string()
            .contains("browser class")
    );
    let mut browser = fixture();
    let wasm = index(&browser, "wasm32-unknown-unknown");
    browser.targets[wasm].runtime.minimum_class = RuntimeClass::Native;
    assert!(browser.validate().is_err());

    let arm64 = index(&manifest, "aarch64-unknown-linux-gnu");
    let edits: [fn(&mut Target); 6] = [
        |target| target.runtime.minimum_class = RuntimeClass::VirtualMachine,
        |target| {
            target
                .runtime
                .hardware_replay
                .as_mut()
                .unwrap()
                .minimum_class = RuntimeClass::Emulated
        },
        |target| {
            target
                .runtime
                .hardware_replay
                .as_mut()
                .unwrap()
                .runner
                .clear()
        },
        |target| {
            target
                .runtime
                .hardware_replay
                .as_mut()
                .unwrap()
                .versions
                .clear()
        },
        |target| {
            target
                .runtime
                .hardware_replay
                .as_mut()
                .unwrap()
                .versions
                .push("os".into())
        },
        |target| {
            target
                .runtime
                .hardware_replay
                .as_mut()
                .unwrap()
                .versions
                .push("chrome".into())
        },
    ];
    for edit in edits {
        let mut manifest = fixture();
        edit(&mut manifest.targets[arm64]);
        assert!(
            manifest
                .validate()
                .unwrap_err()
                .to_string()
                .contains("hardware replay"),
            "{:?}",
            manifest.targets[arm64].runtime.hardware_replay
        );
    }
}
