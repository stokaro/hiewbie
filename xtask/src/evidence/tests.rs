use super::*;
use crate::inspection::tests::linux_report;

fn fixture() -> (Manifest, Target, ArtifactIdentity, ArtifactEvidence) {
    let manifest: Manifest =
        serde_json::from_str(include_str!("../../../build/targets.json")).unwrap();
    let target = manifest.target("x86_64-unknown-linux-gnu").unwrap().clone();
    let inspection = linux_report();
    let identity = inspection.identity.clone();
    let capabilities = vec!["raw.read".to_owned(), "raw.overwrite".to_owned()];
    let report = ArtifactEvidence {
        schema_version: 1,
        identity: identity.clone(),
        state: EvidenceState::RuntimeVerified,
        build: Some(BuildEvidence {
            identity: identity.clone(),
            compiler: target.build.compiler.clone(),
            command: vec!["cargo".into(), "build".into(), "--locked".into()],
            inputs: BTreeMap::from([
                (
                    "rustc".into(),
                    format!("rustc {} generated fixture", target.build.compiler),
                ),
                ("linker".into(), "generated linker provenance".into()),
                ("sysroot".into(), "generated sysroot digest".into()),
            ]),
            compiled_capabilities: capabilities.clone(),
            log_ref: "generated://build-fixture".into(),
            passed: true,
        }),
        inspection: Some(inspection),
        runtime: Some(RuntimeEvidence {
            identity: identity.clone(),
            baseline_id: target.runtime.id.clone(),
            environment: RuntimeEnvironment {
                class: RuntimeClass::VirtualMachine,
                system: target.runtime.system,
                machine: target.runtime.machine.clone(),
                versions: target.runtime.minimum_versions.clone(),
                features: target.runtime.required_features.clone(),
                description: "Generated evidence fixture, never an actual runtime claim.".into(),
            },
            checks: target.runtime.runtime_checks.clone(),
            verified_capabilities: capabilities,
            minimum_runtime_tested: true,
            log_ref: "generated://runtime-fixture".into(),
            passed: true,
        }),
    };
    (manifest, target, identity, report)
}

#[test]
fn complete_consistent_producer_evidence_and_json_roundtrip() {
    let (manifest, target, identity, report) = fixture();
    let roundtrip: ArtifactEvidence =
        serde_json::from_slice(&serde_json::to_vec(&report).unwrap()).unwrap();
    validate(&manifest, &target, &identity, &roundtrip).unwrap();
}

#[test]
fn raw_device_evidence_is_native_only() {
    let (manifest, target, identity, mut report) = fixture();
    let device = "devices.raw".to_owned();
    report
        .build
        .as_mut()
        .unwrap()
        .compiled_capabilities
        .push(device.clone());
    report
        .runtime
        .as_mut()
        .unwrap()
        .verified_capabilities
        .push(device.clone());
    validate(&manifest, &target, &identity, &report).unwrap();

    for target in &manifest.targets {
        let accepted = validate_capabilities(&manifest, target, std::slice::from_ref(&device));
        assert_eq!(
            accepted.is_ok(),
            target.runtime.system != System::Browser,
            "{}: {accepted:?}",
            target.triple
        );
    }
}

#[test]
fn hem_evidence_requires_a_packaged_backend() {
    let (manifest, _, _, _) = fixture();
    let hem = "extensions.hem".to_owned();
    for target in &manifest.targets {
        let accepted = validate_capabilities(&manifest, target, std::slice::from_ref(&hem));
        assert_eq!(
            accepted.is_ok(),
            !target.build.helpers.is_empty(),
            "{}: {accepted:?}",
            target.triple
        );
    }
}

#[test]
fn identity_mismatches_are_rejected_at_every_evidence_stage() {
    let (manifest, target, identity, original) = fixture();
    let mut wrong = original.clone();
    wrong.identity.source_commit = "c".repeat(40);
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
    let mut wrong = original.clone();
    wrong.build.as_mut().unwrap().identity.sha256 = "c".repeat(64);
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
    let mut wrong = original.clone();
    wrong.inspection.as_mut().unwrap().identity.target = "aarch64-unknown-linux-gnu".into();
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
    let mut wrong = original.clone();
    wrong.runtime.as_mut().unwrap().identity.source_commit = "d".repeat(40);
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
    let mut wrong = original;
    wrong.runtime.as_mut().unwrap().identity.size += 1;
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
}

#[test]
fn unbacked_success_and_unsupported_capabilities_cannot_be_promoted() {
    let (manifest, target, identity, original) = fixture();
    let mut wrong = original.clone();
    wrong.runtime = None;
    assert!(
        validate(&manifest, &target, &identity, &wrong)
            .unwrap_err()
            .to_string()
            .contains("no runtime")
    );
    let mut wrong = original.clone();
    wrong.inspection = None;
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
    let mut wrong = original.clone();
    wrong
        .build
        .as_mut()
        .unwrap()
        .compiled_capabilities
        .push("assemble.riscv64".into());
    assert!(
        validate(&manifest, &target, &identity, &wrong)
            .unwrap_err()
            .to_string()
            .contains("unsupported capability")
    );
    let mut wrong = original.clone();
    wrong
        .runtime
        .as_mut()
        .unwrap()
        .verified_capabilities
        .push("decode.x86-64".into());
    assert!(
        validate(&manifest, &target, &identity, &wrong)
            .unwrap_err()
            .to_string()
            .contains("not recorded as compiled")
    );
    for missing in ["terminal-cleanup", "host-inspection"] {
        let mut wrong = original.clone();
        wrong
            .runtime
            .as_mut()
            .unwrap()
            .checks
            .retain(|check| check != missing);
        assert!(
            validate(&manifest, &target, &identity, &wrong)
                .unwrap_err()
                .to_string()
                .contains("omits required scenarios")
        );
    }
}

#[test]
fn newer_runtime_success_does_not_verify_the_selected_floor() {
    let (manifest, target, identity, mut report) = fixture();
    report
        .runtime
        .as_mut()
        .unwrap()
        .environment
        .versions
        .insert("glibc".into(), "2.40".into());
    assert!(
        validate(&manifest, &target, &identity, &report)
            .unwrap_err()
            .to_string()
            .contains("selected minimum")
    );
    report.runtime.as_mut().unwrap().minimum_runtime_tested = false;
    assert!(validate(&manifest, &target, &identity, &report).is_err());
    report.state = EvidenceState::Inspected;
    validate(&manifest, &target, &identity, &report).unwrap();
}

#[test]
fn recorded_output_and_abi_facts_must_agree() {
    let (manifest, target, identity, original) = fixture();
    let mut wrong = original.clone();
    wrong
        .inspection
        .as_mut()
        .unwrap()
        .metadata
        .as_mut()
        .unwrap()
        .glibc_versions = vec!["2.1".into()];
    assert!(
        validate(&manifest, &target, &identity, &wrong)
            .unwrap_err()
            .to_string()
            .contains("disagree")
    );
    let mut wrong = original.clone();
    wrong
        .inspection
        .as_mut()
        .unwrap()
        .tool
        .as_mut()
        .unwrap()
        .output
        .push_str("changed");
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
    let mut wrong = original;
    wrong.inspection.as_mut().unwrap().status = InspectionStatus::Unsupported;
    assert!(validate(&manifest, &target, &identity, &wrong).is_err());
}

#[test]
fn a_macos_floor_selects_its_release_and_other_floors_their_prefix() {
    // Hosted runners report later updates of the selected macOS release.
    for actual in ["15", "15.0", "15.0.1", "15.7.9", "15.8.3"] {
        assert!(
            tests_selected_minimum(System::Macos, "os", actual, "15.0"),
            "{actual}"
        );
    }
    for actual in ["14.7.1", "16.0", "26.1", "15.x", ""] {
        assert!(
            !tests_selected_minimum(System::Macos, "os", actual, "15.0"),
            "{actual}"
        );
    }
    // A selected update must still be reached, and macOS 10 releases keep two numbers.
    assert!(!tests_selected_minimum(System::Macos, "os", "15.1", "15.2"));
    assert!(tests_selected_minimum(
        System::Macos,
        "os",
        "10.15.7",
        "10.15"
    ));
    assert!(!tests_selected_minimum(
        System::Macos,
        "os",
        "10.14.6",
        "10.15"
    ));
    // Other systems and components keep the exact prefix rule.
    assert!(tests_selected_minimum(
        System::Windows,
        "os",
        "10.0.17763",
        "10.0"
    ));
    assert!(!tests_selected_minimum(
        System::Linux,
        "glibc",
        "2.40",
        "2.35"
    ));
    assert!(!tests_selected_minimum(
        System::Linux,
        "os",
        "22.10",
        "22.04"
    ));
}

#[test]
fn a_minimum_runtime_record_needs_the_selected_class_or_stronger() {
    // Linux x64 selects a virtual machine: KVM on the host CPU.
    let (manifest, target, identity, mut report) = fixture();
    assert_eq!(target.runtime.minimum_class, RuntimeClass::VirtualMachine);
    for (class, accepted) in [
        (RuntimeClass::Native, true),
        (RuntimeClass::VirtualMachine, true),
        (RuntimeClass::Emulated, false),
        (RuntimeClass::Browser, false),
    ] {
        report.runtime.as_mut().unwrap().environment.class = class;
        let result = validate(&manifest, &target, &identity, &report);
        assert_eq!(result.is_ok(), accepted, "{class:?}: {result:?}");
    }
    report.runtime.as_mut().unwrap().environment.class = RuntimeClass::Emulated;
    assert!(
        validate(&manifest, &target, &identity, &report)
            .unwrap_err()
            .to_string()
            .contains("ran emulated, weaker than the selected virtual-machine class")
    );
    // A newer-runner record keeps its class without the minimum claim.
    report.runtime.as_mut().unwrap().minimum_runtime_tested = false;
    report.state = EvidenceState::Inspected;
    validate(&manifest, &target, &identity, &report).unwrap();
}

#[test]
fn runtime_classes_order_native_before_virtual_machines_and_emulation() {
    use RuntimeClass::*;
    for (actual, minimum, satisfies) in [
        (Native, Native, true),
        (Native, Emulated, true),
        (VirtualMachine, Native, false),
        (VirtualMachine, VirtualMachine, true),
        (Emulated, VirtualMachine, false),
        (Emulated, Emulated, true),
        (Browser, Browser, true),
        (Browser, Emulated, false),
        (Native, Browser, false),
    ] {
        assert_eq!(
            actual.satisfies(minimum),
            satisfies,
            "{actual:?} for {minimum:?}"
        );
    }
}
