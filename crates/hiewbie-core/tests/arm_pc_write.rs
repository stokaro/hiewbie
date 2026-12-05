#[path = "../../../tests/fixtures/arm_pc_write_conformance.rs"]
mod conformance;

#[test]
fn arm_pc_writes_respect_thumb_it_and_runtime_register_state() {
    assert_eq!(conformance::check(), 174);
}

#[test]
fn register_branches_validate_fields_and_keep_exact_boundaries() {
    assert_eq!(conformance::check_register_exchange(), 28_900);
}
