#[path = "../../../tests/fixtures/netware_shared_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/netware_images.rs"]
mod netware_fixture;

#[test]
fn packed_netware_remains_opaque_and_raw() {
    assert_eq!(conformance::check_packed(), 1);
}

#[test]
fn sharelib_preserves_checked_byte_ranges_and_independent_host_metadata() {
    assert_eq!(conformance::check_shared(), 13);
}

#[test]
fn netware_file_only_references_preserve_checked_local_fixups() {
    assert_eq!(conformance::check_file_references(), 24);
}
