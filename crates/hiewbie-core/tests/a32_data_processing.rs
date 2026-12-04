#[path = "../../../tests/fixtures/a32_data_processing_conformance.rs"]
mod conformance;

#[test]
fn a32_data_processing_preserves_allocations_and_checks_operands() {
    assert_eq!(conformance::check_operands(), 316);
}

#[test]
fn a32_alu_pc_writes_preserve_checked_targets_and_reference_navigation() {
    assert_eq!(conformance::check_pc_writes(), 84);
}
