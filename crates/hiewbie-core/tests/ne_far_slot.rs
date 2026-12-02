#[path = "../../../tests/fixtures/ne_far_slot_conformance.rs"]
mod conformance;
#[allow(dead_code)]
#[path = "../../../tests/fixtures/ne_images.rs"]
mod ne_fixture;

#[test]
fn ne_far_slots_resolve_through_one_complete_internal_fixup() {
    assert_eq!(conformance::check(), 16);
}
