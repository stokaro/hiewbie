#[path = "../../../tests/fixtures/thumb_integer_conformance.rs"]
mod conformance;

#[test]
fn thumb_integer_forms_keep_operands_and_instruction_boundaries() {
    assert!(conformance::check() > 0);
}

#[test]
fn arm32_instruction_fetch_does_not_cross_the_address_space() {
    assert_eq!(conformance::check_thumb_fetch_address_limit(), 28);
    assert_eq!(conformance::check_a32_fetch_address_limit(), 4);
}

#[test]
fn thumb_links_and_pc_moves_have_checked_boundaries_and_targets() {
    assert_eq!(conformance::check_thumb_link_and_pc_move(), 28);
}
