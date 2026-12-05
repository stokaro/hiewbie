#[path = "../../../tests/fixtures/arm_system_conformance.rs"]
mod conformance;

#[test]
fn arm_system_forms_preserve_revision_condition_and_opcode_boundaries() {
    assert_eq!(conformance::check(), 17918);
}

#[test]
fn arm_exception_returns_preserve_width_and_revision() {
    assert_eq!(conformance::check_exception_returns(), 3158);
}
