#[path = "../../../tests/fixtures/arm_literal_conformance.rs"]
mod conformance;

#[test]
fn arm_literal_loads_share_decode_and_reference_addresses() {
    assert_eq!(conformance::check(), 126);
}

#[test]
fn a32_single_transfers_keep_checked_operands_and_reference_boundaries() {
    assert_eq!(conformance::check_a32_single_transfers(), 318);
}

#[test]
fn a32_extra_transfers_keep_checked_operands_and_reference_boundaries() {
    assert_eq!(conformance::check_a32_extra_transfers(), 458);
}
