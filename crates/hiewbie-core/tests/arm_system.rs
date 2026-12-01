#[path = "../../../tests/fixtures/arm_system_conformance.rs"]
mod conformance;

#[test]
fn arm_system_forms_preserve_revision_condition_and_opcode_boundaries() {
    assert_eq!(conformance::check(), 394);
}
