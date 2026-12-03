#[path = "../../../tests/fixtures/dos_near_slot_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos_fixture;

#[test]
fn dos_near_pointer_navigation_and_reference_search_share_checked_cs() {
    assert_eq!(conformance::check(), 20);
}

#[test]
fn com_pointer_navigation_and_reference_search_use_stored_segment() {
    assert_eq!(conformance::check_com(), 38);
}
