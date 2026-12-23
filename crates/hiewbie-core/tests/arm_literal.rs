#[path = "../../../tests/fixtures/arm_literal_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/arm_mode_navigation_conformance.rs"]
mod mode_navigation;

#[test]
fn arm_and_thumb_overrides_change_the_first_row_in_le_be32_and_be8() {
    assert_eq!(mode_navigation::check_mode_switches(), 15);
}

#[test]
fn an_instruction_search_stays_in_the_regions_of_its_instruction_set() {
    assert_eq!(mode_navigation::check_instruction_search(), 12);
}

#[test]
fn thumb_branch_mode_survives_the_end_of_an_elf_mapping_section() {
    assert_eq!(mode_navigation::check(), 9);
}

#[test]
fn rejected_a32_multiply_preserves_linked_elf_navigation_and_undo() {
    assert_eq!(mode_navigation::check_a32_multiply_navigation(), 3);
}

#[test]
fn rejected_a32_media_word_preserves_linked_elf_navigation_and_undo() {
    assert_eq!(mode_navigation::check_a32_media_navigation(), 3);
}

#[test]
fn a32_bit_fields_and_wide_moves_preserve_linked_elf_navigation_and_undo() {
    assert_eq!(mode_navigation::check_a32_bit_field_navigation(), 6);
}

#[test]
fn rejected_a32_register_branch_keeps_linked_elf_references_framed() {
    assert_eq!(mode_navigation::check_a32_register_branch_navigation(), 3);
}

#[test]
fn rejected_a32_monitor_call_keeps_linked_elf_references_framed() {
    assert_eq!(mode_navigation::check_a32_monitor_call_navigation(), 3);
}

#[test]
fn reserved_cp15_memory_words_never_supply_linked_elf_references() {
    assert_eq!(mode_navigation::check_cp15_memory_navigation(), 6);
}

#[test]
fn a32_preload_uses_checked_elf_mappings_for_decode_and_references() {
    assert_eq!(mode_navigation::check_a32_preload_navigation(), 12);
}

#[test]
fn a32_pli_reference_tracks_the_active_arm_profile() {
    assert_eq!(mode_navigation::check_a32_pli_navigation(), 15);
}

#[test]
fn returning_to_thumb_reference_hits_keeps_scanned_it_state() {
    assert_eq!(mode_navigation::check_thumb_reference_history(), 4);
}

#[test]
fn arm_literal_loads_share_decode_and_reference_addresses() {
    assert_eq!(conformance::check(), 126);
}

#[test]
fn arm_transfers_preserve_the_encoded_sign_of_zero() {
    assert_eq!(conformance::check_arm_transfer_zero_offsets(), 138);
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

#[test]
fn thumb_dual_transfers_preserve_operands_and_complete_rows() {
    assert_eq!(conformance::check_thumb_dual_transfers(), 99376);
}

#[test]
fn thumb_dual_literal_keeps_mapping_and_refreshes_reference_hits() {
    assert_eq!(mode_navigation::check_thumb_dual_navigation(), 3);
}
