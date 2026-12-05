#[path = "../../../tests/fixtures/macho_dyld_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/macho_dyld.rs"]
mod dyld_fixture;

#[test]
fn unreadable_import_names_leave_checked_bindings_and_rebases() {
    assert_eq!(conformance::check_independent_chains(), 6);
}

#[test]
fn malformed_chained_imports_keep_other_imports_and_local_references() {
    assert_eq!(conformance::check_malformed_chain_imports(), 3);
}

#[test]
fn legacy_threaded_binds_keep_table_records_checked_slots_and_local_references() {
    assert_eq!(conformance::check_threaded_binds(), 9);
}

#[test]
fn segmented_chains_keep_physical_slots_and_checked_preferred_targets() {
    assert_eq!(conformance::check_segmented_chains(), 7);
}

#[test]
fn four_byte_chain_strides_keep_firmware_and_kernel_slots_distinct() {
    assert_eq!(conformance::check_four_byte_chains(), 11);
}

#[test]
fn cache_chains_keep_slot_records_without_local_targets() {
    assert_eq!(conformance::check_cache_chains(), 6);
}

#[test]
fn firmware_sections_keep_file_and_virtual_chain_starts_distinct() {
    assert_eq!(conformance::check_firmware_chains(), 8);
}
