#[path = "../../../tests/fixtures/macho_data_conformance.rs"]
mod conformance;

#[test]
fn macho_inline_data_has_source_and_target_records_but_no_branch() {
    assert_eq!(conformance::check_mapped_inline_data(), 8);
}

#[test]
fn malformed_inline_data_preserves_raw_records_and_partial_results() {
    assert_eq!(conformance::check_malformed_inline_data(), 8);
}

#[test]
fn inline_data_is_revalidated_after_member_switches_and_edits() {
    assert_eq!(conformance::check_member_selection_and_edits(), 4);
}

#[test]
fn x86_decode_and_references_stop_at_macho_data() {
    assert_eq!(conformance::check_x86_boundary(), 1);
}

#[test]
fn x86_instruction_search_stops_at_macho_data() {
    assert_eq!(conformance::check_instruction_search_data_boundaries(), 12);
}

#[test]
fn a64_branch_navigation_and_f6_refuse_marked_data_as_code() {
    assert_eq!(conformance::check_marked_branch_destination(), 1);
}

#[test]
fn x86_branch_navigation_refuses_marked_data_and_keeps_pointer_slots() {
    assert_eq!(conformance::check_x86_marked_branch_navigation(), 2);
}

#[test]
fn x86_f6_keeps_data_references_separate_from_branch_destinations() {
    assert_eq!(conformance::check_x86_marked_branch_references(), 2);
}
