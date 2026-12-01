#[path = "../../../tests/fixtures/thumb_integer_conformance.rs"]
mod conformance;

#[test]
fn thumb_integer_forms_keep_operands_and_instruction_boundaries() {
    assert!(conformance::check() > 0);
}
