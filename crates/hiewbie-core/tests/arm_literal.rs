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

#[test]
fn raw_arm_data_operands_open_hex_and_restore_decode() {
    assert_eq!(conformance::check_raw_arm_data_navigation(), 32);
}

#[test]
fn arm_branch_slots_fit_in_the_32_bit_address_space() {
    assert_eq!(conformance::check_arm_branch_slot_address_limit(), 8);
}
