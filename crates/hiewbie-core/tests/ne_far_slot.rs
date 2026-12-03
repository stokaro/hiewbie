#[path = "../../../tests/fixtures/ne_far_slot_conformance.rs"]
mod conformance;
#[allow(dead_code)]
#[path = "../../../tests/fixtures/ne_images.rs"]
mod ne_fixture;

#[test]
fn ne_far_slots_resolve_through_one_complete_internal_fixup() {
    assert_eq!(conformance::check(), 16);
}

#[test]
fn ne_near_slots_resolve_stored_offsets_and_complete_same_segment_fixups() {
    assert_eq!(conformance::check_near(), 7);
}
