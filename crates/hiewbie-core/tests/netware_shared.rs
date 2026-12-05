#[path = "../../../tests/fixtures/netware_shared_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/netware_images.rs"]
mod netware_fixture;

#[test]
fn sharelib_preserves_checked_byte_ranges_and_independent_host_metadata() {
    assert_eq!(conformance::check_shared(), 10);
}
