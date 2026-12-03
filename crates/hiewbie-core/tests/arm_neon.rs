#[path = "../../../tests/fixtures/arm_neon_conformance.rs"]
mod conformance;

#[test]
fn arm_neon_same_length_matrix_and_thumb_it_state() {
    assert!(conformance::check() > 0);
}

#[test]
fn arm_neon_structure_transfer_matrix_and_thumb_it_state() {
    assert!(conformance::check_structure_transfers() > 0);
}

#[test]
fn arm_neon_miscellaneous_matrix_and_thumb_it_constraints() {
    assert!(conformance::check_miscellaneous() > 0);
}

#[test]
fn arm_neon_immediate_matrix_and_thumb_it_state() {
    assert!(conformance::check_immediates() > 0);
}

#[test]
fn arm_neon_mixed_widths_lanes_and_permutations() {
    assert!(conformance::check_mixed_and_permute() > 0);
}

#[test]
fn arm_neon_register_transfer_matrix_and_thumb_it_state() {
    assert!(conformance::check_register_transfers() > 0);
}
