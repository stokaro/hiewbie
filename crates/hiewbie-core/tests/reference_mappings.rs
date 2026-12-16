#[path = "../../../tests/fixtures/reference_mapping_conformance.rs"]
mod conformance;

#[test]
fn references_require_complete_unambiguous_mappings() {
    assert_eq!(conformance::check(), 64);
}

#[test]
fn hiew_hint_memory_operands_participate_in_f6() {
    assert_eq!(conformance::check_hiew_hint_references(), 8);
}

#[test]
fn reference_selection_limits_candidate_starts_in_each_profile_and_stride() {
    assert_eq!(conformance::check_selection_scope(), 12);
}

#[test]
fn branch_navigation_checks_source_slot_and_destination_mappings() {
    assert_eq!(conformance::check_branch_navigation(), 9);
}
