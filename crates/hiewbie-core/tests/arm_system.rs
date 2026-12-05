#[path = "../../../tests/fixtures/arm_system_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/arm_media_conformance.rs"]
mod media;

#[test]
fn arm_media_checks_a32_selectors_and_t32_scalar_profiles() {
    assert_eq!(media::check_a32(), 3426);
    assert_eq!(media::check_t32(), 138);
}

#[test]
fn a32_bit_fields_and_wide_moves_keep_operands_and_revision_boundaries() {
    assert_eq!(media::check_a32_bit_fields_and_wide_moves(), 8280);
}

#[test]
fn arm_system_forms_preserve_revision_condition_and_opcode_boundaries() {
    assert_eq!(conformance::check(), 18598);
}

#[test]
fn a32_multiple_transfers_preserve_address_modes_and_revision_constraints() {
    assert_eq!(conformance::check_a32_multiple_transfers(), 30720);
}

#[test]
fn arm_exception_returns_preserve_width_and_revision() {
    assert_eq!(conformance::check_exception_returns(), 3158);
}

#[test]
fn return_state_stores_validate_fixed_fields_and_destination_modes() {
    assert_eq!(conformance::check_return_state_stores(), 2492);
}

#[test]
fn a32_literal_preload_checks_displacements_and_address_boundaries() {
    assert_eq!(conformance::check_a32_literal_preload(), 32792);
}

#[test]
fn a32_preload_register_forms_and_reserved_slots_respect_profiles() {
    assert_eq!(conformance::check_a32_preload_profiles(), 168);
}

#[test]
fn processor_state_changes_preserve_profiles_and_reject_invalid_fields() {
    assert_eq!(conformance::check_processor_state_changes(), 19500);
}

#[test]
fn breakpoints_and_wide_hints_preserve_instruction_boundaries_and_it() {
    assert_eq!(conformance::check_breakpoints_and_wide_hints(), 1068);
}

#[test]
fn arm_monitor_calls_check_condition_immediates_and_thumb_it() {
    assert_eq!(conformance::check_monitor_call_fields(), 848);
    assert_eq!(conformance::check_thumb_monitor_call_it(), 10);
}

#[test]
fn banked_register_transfers_use_the_a32_and_t32_selector_fields() {
    assert_eq!(conformance::check_banked_register_transfers(), 9250);
}

#[test]
fn arm_exclusive_transfers_keep_checked_operands_and_complete_rows() {
    assert_eq!(conformance::check_exclusive_transfers(), 34872);
}
